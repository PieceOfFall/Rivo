use crate::{
    Breakpoints, Session,
    runtime::{self, Events},
    session::types::Phase,
    vm::Sources,
};
use anyhow::{Context, Result, bail, ensure};
use parking_lot::Mutex;
use rivo_core::{Budget, Project};
use rivo_java::Index;
use rivo_jdwp::Connection;
use rivo_process::Supervisor;
use rivo_project::ProjectModel;
use rivo_run::RunRequest;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::{net::TcpListener, sync::watch};

const MAX_ACTIVE: usize = 8;
const RETAIN_STOPPED: usize = 5;

pub struct Manager {
    pub breakpoints: Breakpoints,
    pub(crate) project: Project,
    next: AtomicU64,
    pub(crate) dumps: crate::dumps::Files,
    sessions: Mutex<VecDeque<Arc<Session>>>,
}

impl Manager {
    pub fn new(project: Project) -> Self {
        Self {
            breakpoints: Breakpoints::new(project.clone()),
            project,
            dumps: Default::default(),
            next: AtomicU64::new(1),
            sessions: Mutex::default(),
        }
    }
    fn retained(&self) -> Vec<Arc<Session>> {
        let mut sessions = self.sessions.lock();
        let mut stopped = 0;
        sessions.retain(|session| {
            if session.active() {
                true
            } else {
                stopped += 1;
                stopped <= RETAIN_STOPPED
            }
        });
        let mut out: Vec<_> = sessions.iter().cloned().collect();
        out.sort_by_key(|s| !s.active());
        out
    }
    fn unknown_session(&self, id: &str) -> String {
        if id.parse::<u64>().is_ok_and(|n| {
            (1..self.next.load(Ordering::Relaxed)).contains(&n) && n.to_string() == id
        }) {
            format!("Debug session '{id}' is no longer retained.")
        } else {
            format!("SESSION_NOT_FOUND: Session '{id}' was never allocated.")
        }
    }

    pub fn status(&self, id: Option<&str>) -> Result<Value> {
        let mut sessions = self.retained();
        if let Some(id) = id {
            sessions.retain(|s| s.id == id);
            ensure!(!sessions.is_empty(), self.unknown_session(id));
        }
        let mut result = json!({"sessions":sessions.iter().map(|s|s.status()).collect::<Vec<_>>()});
        if let Some(s) = sessions.iter().find(|s| s.active()) {
            result["activeSessionId"] = json!(s.id);
        }
        Ok(result)
    }
    pub fn session(&self, id: Option<&str>) -> Result<Arc<Session>> {
        let sessions = self.retained();
        if let Some(id) = id {
            return sessions
                .into_iter()
                .find(|s| s.id == id)
                .with_context(|| self.unknown_session(id));
        }
        let mut active = sessions.into_iter().filter(|s| s.active());
        let session = active.next().context(
            "No active debug sessions. Start a debug session first using 'start_debugger_session'.",
        )?;
        ensure!(
            active.next().is_none(),
            "Multiple active sessions. Provide sessionId from xdebug_get_debugger_status."
        );
        Ok(session)
    }

    /// The JVM connects back to an ephemeral loopback socket. No listening
    /// JDWP service is opened by the child.
    pub async fn launch(
        &self,
        index: Arc<Index>,
        runs: &Supervisor,
        request: RunRequest,
        grace: Duration,
        budget: &Budget,
    ) -> Result<Value> {
        ensure!(
            self.retained().iter().filter(|s| s.active()).count() < MAX_ACTIVE,
            "Too many active debug sessions"
        );
        let project = self.project.clone();
        let startup = budget.clone();
        let (model, config, sources) = tokio::task::spawn_blocking(move || {
            let mut config = request.resolve(&project, &index, &startup)?;
            if request.file_path.is_some()
                && let rivo_run::Target::Main(name) = &config.target
            {
                config.name = name.rsplit('.').next().unwrap_or(name).to_owned();
            }
            let db = index.snapshot(&startup)?;
            let sources = Sources::build(&project, &db, &startup)?;
            Ok::<_, anyhow::Error>((ProjectModel::discover(&project, &startup)?, config, sources))
        })
        .await??;
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let vm_arg = format!(
            "-agentlib:jdwp=transport=dt_socket,server=n,suspend=y,address={}",
            listener.local_addr()?
        );
        let cmd =
            rivo_run::prepare(&self.project, &model, &config, &[vm_arg.into()], budget).await?;
        budget.check()?;
        let session = runs.start(&self.project, &config.name, cmd)?;
        let result=async{
            let socket=tokio::select!{
                conn=listener.accept()=>conn?.0,
                exit=session.wait(budget.remaining(),&budget.cancel)=>{
                    match exit?{
                        Some(code)=>bail!("Process exited with code {code} before connecting the debugger. {}",session.preview(2048).await?),
                        None=>bail!("Timed out waiting for the JVM debugger"),
                    }
                }
            };
            drop(listener);
            let stream=socket.into_std()?;
            let wire=tokio::task::spawn_blocking(move||Connection::handshake(stream)).await??;
            let handle=self.connect(wire,sources,config.name.clone(),Some(config.name),Some(session.clone()))?;
            handle.start_result(grace,budget).await
        }.await;
        if result.is_err() {
            session.stop();
        }
        result
    }

    pub(crate) fn connect(
        &self,
        wire: Connection,
        sources: Sources,
        name: String,
        config: Option<String>,
        process: Option<rivo_process::Session>,
    ) -> Result<Arc<Session>> {
        let mut sessions = self.sessions.lock();
        ensure!(
            sessions.iter().filter(|s| s.active()).count() < MAX_ACTIVE,
            "Too many active debug sessions"
        );
        let id = self.next.fetch_add(1, Ordering::Relaxed).to_string();
        let (sender, rx) = mpsc::sync_channel(64);
        let (status, state) = watch::channel(Default::default());
        let events = Arc::new(Events::new(&id, self.dumps.clone()));
        let handle = Arc::new(Session {
            id,
            name,
            config,
            process: process.clone(),
            state,
            sender,
            events: events.clone(),
        });
        sessions.push_front(handle.clone());
        let bp = self.breakpoints.clone();
        let tx = status.clone();
        let collector = events.clone();
        let target = process.clone();
        tokio::spawn(async move {
            let finished = tokio::task::spawn_blocking(move || {
                runtime::drive(wire, sources, target, bp, collector, tx, rx)
            })
            .await;
            match finished {
                Ok(Ok(())) => {}
                Ok(Err(err)) => events.error("", &err.to_string()),
                Err(err) => events.error("", &err.to_string()),
            }
            let mut code = None;
            if let Some(run) = process {
                let token = rivo_core::CancellationToken::new();
                code = run
                    .wait(Duration::from_secs(5), &token)
                    .await
                    .unwrap_or_default();
                if code.is_none() {
                    run.stop();
                    code = run
                        .wait(Duration::from_secs(1), &token)
                        .await
                        .unwrap_or_default();
                }
            }
            status.send_modify(|state| {
                state.phase = Phase::Stopped;
                state.exit = code;
                state.position = None;
            });
        });
        Ok(handle)
    }
}
