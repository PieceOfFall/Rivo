//! Each module owns both the public contract and binding for one family of tools.
//! Shared validation and authorization happen before Invocation is constructed.

mod code;
mod database;
mod execution;
mod insights;
mod integrations;
mod workspace;
use crate::{
    Workspace,
    schema::{Tool, string, tool},
};
use anyhow::Result;
use rivo_core::Budget;
use serde_json::Value;
use std::{future::Future, ops::Deref, pin::Pin, sync::Arc};

pub(crate) struct Invocation {
    pub workspace: Arc<Workspace>,
    pub session: crate::Session,
    pub database_write: bool,
    pub enhanced: bool,
    pub name: &'static str,
    pub args: Value,
    pub budget: Budget,
}

type Task = Pin<Box<dyn Future<Output = Result<Value>> + Send>>;
type Handler = Box<dyn Fn(Invocation) -> Task + Send + Sync>;
pub(crate) struct Binding {
    spec: Tool,
    run: Option<Handler>,
}
impl Deref for Binding {
    type Target = Tool;
    fn deref(&self) -> &Self::Target {
        &self.spec
    }
}
impl Binding {
    pub async fn invoke(&self, request: Invocation) -> Result<Value> {
        let call = self
            .run
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Router requires a tool name"))?;
        call(request).await
    }
}
struct Registry {
    bindings: Vec<Binding>,
    enhanced: bool,
}
impl Registry {
    fn asynchronous<F, Fut>(&mut self, spec: Tool, handler: F)
    where
        F: Fn(Invocation) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Value>> + Send + 'static,
    {
        self.bindings.push(Binding {
            spec,
            run: Some(Box::new(move |i| Box::pin(handler(i)))),
        })
    }
    fn blocking(&mut self, spec: Tool, handler: fn(Invocation) -> Result<Value>) {
        self.asynchronous(spec, move |i| async move {
            tokio::task::spawn_blocking(move || {
                i.budget.check()?;
                handler(i)
            })
            .await?
        })
    }
}
pub(crate) fn bindings(config: &crate::Config) -> Vec<Binding> {
    let enhanced = config.enhanced;
    let router=tool("execute_tool","Invoke a tool with a command like search_file --q '*.java'. Use quoted JSON for array and object values.")
        .req("command",string(),"Tool name followed by --name value pairs.");
    let mut registry = Registry {
        bindings: vec![Binding {
            spec: router,
            run: None,
        }],
        enhanced,
    };
    workspace::register(&mut registry);
    code::register(&mut registry);
    database::register(&mut registry);
    execution::register(&mut registry);
    integrations::register(&mut registry);
    if enhanced {
        insights::register(&mut registry, config);
    }
    registry.bindings
}
