//! One request per process. Kotlin supplies compiled user lambdas. Rust owns
//! registration, grouping, lazy input resolution and report validation.
mod inputs;
use super::{
    compiler::Project,
    psi::{Element, PsiFile},
};
use crate::run::{MAX_OUTPUT, MAX_PROBLEMS, Report};
use anyhow::{Context, Result, ensure};
use inputs::Inputs;
use jni::{
    Env, bind_java_type,
    objects::{Global, JClass, JObjectArray, JString, LoaderContext},
};
use std::{
    fs::File,
    io::Write,
    sync::{Mutex, OnceLock},
};

bind_java_type! {
    Local => kotlin.jvm.functions.Function2,
    methods { fn invoke(file: JObject, context: JObject) -> JObject }
}
bind_java_type! {
    GlobalAction => kotlin.jvm.functions.Function1,
    methods { fn invoke(context: JObject) -> JObject }
}
bind_java_type! {
    LocalInspection => rivo.bridge.LocalInspection,
    type_map { Local => kotlin.jvm.functions.Function2 },
    constructors { fn new(action: Local) }
}
bind_java_type! {
    GlobalInspection => rivo.bridge.GlobalInspection,
    type_map { GlobalAction => kotlin.jvm.functions.Function1 },
    constructors { fn new(action: GlobalAction) }
}
bind_java_type! {
    Api => rivo.bridge.InspectionApiKt,
    type_map {
        Local => kotlin.jvm.functions.Function2,
        GlobalAction => kotlin.jvm.functions.Function1,
        LocalInspection => rivo.bridge.LocalInspection,
        GlobalInspection => rivo.bridge.GlobalInspection,
    },
    native_methods_export = false,
    native_methods {
        static fn local_inspection(action: Local) -> LocalInspection,
        static fn global_inspection(action: GlobalAction) -> GlobalInspection,
    }
}
bind_java_type! {
    Inspection => rivo.bridge.Inspection,
    type_map { Element => com.intellij.psi.PsiElement, PsiFile => com.intellij.psi.PsiFile },
    constructors { fn new(group: jint) },
    fields { group { sig = jint, get = group } },
    native_methods_export = false,
    native_methods {
        fn find_psi_file_by_relative_to_project_path(path: JString) -> PsiFile,
        fn register_problem(element: Element, message: JString),
    }
}
bind_java_type! { Script => .RivoScript, constructors { fn new(args: JString[]) } }

#[derive(Default)]
struct Actions {
    local: Vec<Global<Local<'static>>>,
    global: Vec<Global<GlobalAction<'static>>>,
}

#[derive(Default)]
struct Reports {
    rows: Vec<Report>,
    bytes: usize,
}

// The JVM may call back on a different thread. Do not hold these locks
// while invoking script code or accessing the compiler.
static ACTIONS: Mutex<Actions> = Mutex::new(Actions {
    local: Vec::new(),
    global: Vec::new(),
});
static INPUTS: OnceLock<Inputs> = OnceLock::new();
static REPORTS: Mutex<Reports> = Mutex::new(Reports {
    rows: Vec::new(),
    bytes: 0,
});

impl ApiNativeInterface for ApiAPI {
    type Error = jni::errors::Error;

    fn local_inspection<'l>(
        env: &mut Env<'l>,
        _: JClass<'l>,
        action: Local<'l>,
    ) -> jni::errors::Result<LocalInspection<'l>> {
        let item = LocalInspection::new(env, &action)?;
        let action = env.new_global_ref(&action)?;
        ACTIONS.lock().unwrap().local.push(action);
        Ok(item)
    }

    fn global_inspection<'l>(
        env: &mut Env<'l>,
        _: JClass<'l>,
        action: GlobalAction<'l>,
    ) -> jni::errors::Result<GlobalInspection<'l>> {
        let item = GlobalInspection::new(env, &action)?;
        let action = env.new_global_ref(&action)?;
        ACTIONS.lock().unwrap().global.push(action);
        Ok(item)
    }
}

fn inputs() -> Result<&'static Inputs> {
    INPUTS.get().context("No inspection inputs")
}

#[derive(Debug, thiserror::Error)]
enum CallbackError {
    #[error(transparent)]
    Jni(#[from] jni::errors::Error),
    #[error(transparent)]
    Input(#[from] anyhow::Error),
}

impl InspectionNativeInterface for InspectionAPI {
    type Error = CallbackError;

    fn find_psi_file_by_relative_to_project_path<'l>(
        env: &mut Env<'l>,
        this: Inspection<'l>,
        path: JString<'l>,
    ) -> Result<PsiFile<'l>, Self::Error> {
        let group = this.group(env)?;
        let path = path.try_to_string(env)?;
        Ok(inputs()?.lookup(env, group, path.strip_prefix("./").unwrap_or(&path))?)
    }

    fn register_problem<'l>(
        env: &mut Env<'l>,
        this: Inspection<'l>,
        element: Element<'l>,
        message: JString<'l>,
    ) -> Result<(), Self::Error> {
        let mut report = || -> Result<()> {
            let group = this.group(env)?;
            let file = inputs()?.index(env, group, &element)?;
            let range = element.get_text_range(env)?;
            let start = range.get_start_offset(env)?.try_into()?;
            let end = range.get_end_offset(env)?.try_into()?;
            let message = message.try_to_string(env)?;
            let mut reports = REPORTS.lock().unwrap();
            reports.bytes += message.len();
            ensure!(
                reports.bytes <= MAX_OUTPUT && reports.rows.len() < MAX_PROBLEMS,
                "Inspection report too large"
            );
            reports.rows.push(Report {
                file,
                start,
                end,
                message,
            });
            Ok(())
        };
        Ok(report()?)
    }
}

pub(super) fn run(env: &mut Env, project: &Project) -> Result<()> {
    let files = Inputs::load(env, project)?;
    ensure!(INPUTS.set(files).is_ok(), "Worker cannot run two scripts");
    ApiAPI::get(env, &LoaderContext::default())?;
    InspectionAPI::get(env, &LoaderContext::default())?;
    let args = JObjectArray::<JString>::new(env, 0, JString::default())?;
    let _script = Script::new(env, &args)?;
    let actions = std::mem::take(&mut *ACTIONS.lock().unwrap());
    ensure!(
        !actions.local.is_empty() || !actions.global.is_empty(),
        "No inspections registered"
    );

    let files = inputs()?;
    for (&id, group) in &files.groups {
        env.with_local_frame(16, |env| -> Result<()> {
            let context = Inspection::new(env, id)?;
            for &index in &group.targets {
                env.with_local_frame(16, |env| -> Result<()> {
                    let file = files.parse(env, index)?;
                    for action in &actions.local {
                        action.invoke(env, &file, &context)?;
                    }
                    Ok(())
                })?;
            }
            for action in &actions.global {
                action.invoke(env, &context)?;
            }
            Ok(())
        })?;
    }
    let reports = std::mem::take(&mut *REPORTS.lock().unwrap());
    let data = serde_json::to_vec(&reports.rows)?;
    ensure!(data.len() <= MAX_OUTPUT, "Inspection report too large");
    File::create_new("reports.json")?.write_all(&data)?;
    Ok(())
}
