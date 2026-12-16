use super::{Invocation, Registry, scoped};
use crate::{
    number,
    schema::{Access, boolean, choices, int, string, tool},
};
use anyhow::{Result, ensure};
use rivo_core::Budget;
use serde_json::Value;
use std::time::Duration;

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(tool("xdebug_attach_to_process","Connect to a project JVM already listening for local debugging, without restarting it.")
        .req("pid",int(),"PID of a JVM running in the current project.")
        .opt("debuggerKind",string(),"Name of the local debugger.")
        .opt("timeout",int(),"Wait up to this many milliseconds.")
        .access(Access::Execute),attach);
    registry.asynchronous(
        super::super::run::launch_fields(tool(
            "xdebug_start_debugger_session",
            "Start a JVM debugger with a configuration or source run point.",
        ))
        .opt(
            "timeout",
            int(),
            "Session startup timeout, in milliseconds.",
        )
        .opt(
            "graceWaitMs",
            int(),
            "Time to wait for the first pause or exit.",
        )
        .access(Access::Execute),
        launch,
    );
    registry.blocking(
        scoped(
            "xdebug_get_debugger_status",
            "List active and recently stopped sessions.",
        ),
        |i| i.workspace.debugger.status(i.args["sessionId"].as_str()),
    );
    registry.asynchronous(
        scoped(
            "xdebug_control_session",
            "Control execution and drain breakpoint or tracepoint events.",
        )
        .req(
            "action",
            choices(&[
                "STEP_INTO",
                "STEP_OVER",
                "STEP_OUT",
                "RESUME",
                "PAUSE",
                "STOP",
                "WAIT_FOR_PAUSE",
                "DRAIN_EVENTS",
            ]),
            "Debugger action.",
        )
        .opt(
            "timeout",
            int(),
            "Wait time in milliseconds. Zero resumes without waiting.",
        )
        .opt("eventsLimit", int(), "Limit each event tail.")
        .opt(
            "clearEventsAfterRead",
            boolean(),
            "Compatibility setting. Returned events are consumed.",
        ),
        control,
    );
    registry.asynchronous(
        scoped(
            "xdebug_set_breakpoints_muted",
            "Mute or enable the breakpoints for this session.",
        )
        .req("muted", boolean(), "Mute breakpoint events."),
        control,
    );
    registry.asynchronous(
        scoped(
            "xdebug_run_to_line",
            "Resume to a specific executable location.",
        )
        .req("filePath", string(), "Source file.")
        .req("line", int(), "1-based source line.")
        .opt("timeout", int(), "Pause wait in milliseconds."),
        control,
    );
    registry.asynchronous(
        scoped(
            "xdebug_get_process_output",
            "Read captured debuggee output, using half-open zero-based line ranges.",
        )
        .opt("startLine", int(), "First output line, starting at zero.")
        .opt("maxLines", int(), "Maximum lines per page."),
        control,
    );
    registry.asynchronous(
        scoped(
            "jvm_debug_get_thread_dump",
            "Capture one or more JVM thread dumps and restore the previous suspend state.",
        )
        .opt(
            "includeExtended",
            boolean(),
            "Include extended metadata when available.",
        )
        .opt("count", int(), "Number of dumps from 1 to 10.")
        .opt(
            "interval",
            int(),
            "Interval between starts in milliseconds.",
        )
        .opt("timeout", int(), "Time limit per dump in milliseconds."),
        control,
    );
}

async fn attach(i: Invocation) -> Result<Value> {
    let pid = number(&i.args, "pid", 0)?.try_into()?;
    let kind = i.args["debuggerKind"].as_str();
    i.workspace
        .debugger
        .attach(i.workspace.index.clone(), pid, kind, &i.budget)
        .await
}

async fn launch(i: Invocation) -> Result<Value> {
    let timeout = number(&i.args, "timeout", 60000)?;
    let grace = number(&i.args, "graceWaitMs", 2000)?;
    ensure!(grace <= 300_000, "Grace interval exceeds five minutes");
    let budget = Budget::new(i.budget.cancel, Duration::from_millis(timeout as u64));
    let w = &i.workspace;
    w.debugger
        .launch(
            w.index.clone(),
            &w.runs,
            serde_json::from_value(i.args)?,
            Duration::from_millis(grace as u64),
            &budget,
        )
        .await
}

async fn control(i: Invocation) -> Result<Value> {
    let s = i.workspace.debugger.session(i.args["sessionId"].as_str())?;
    let num = |key, default| number(&i.args, key, default);
    let duration = |ms| Duration::from_millis(ms as u64);
    match i.name {
        "xdebug_control_session" => {
            let wait = num("timeout", 30_000)?;
            let budget = Budget::new(i.budget.cancel, duration(wait + 5000));
            s.control(serde_json::from_value(i.args)?, &budget).await
        }
        "xdebug_run_to_line" => {
            let wait = duration(num("timeout", 30_000)?);
            s.run_to(
                &i.workspace.project,
                crate::string(&i.args, "filePath")?,
                num("line", 0)?.try_into()?,
                wait,
                &i.budget,
            )
            .await
        }
        "xdebug_set_breakpoints_muted" => s.mute(i.args["muted"] == true, &i.budget).await,
        "xdebug_get_process_output" => {
            ensure!(
                i.args["startLine"].as_i64().is_none_or(|n| n >= 0),
                "startLine cannot be negative."
            );
            ensure!(
                i.args["maxLines"].as_i64().is_none_or(|n| n >= 1),
                "maxLines must be between 1 and 10000."
            );
            let start = if i.args["startLine"].is_null() {
                None
            } else {
                Some(num("startLine", 0)?)
            };
            s.output(start, num("maxLines", 100)?).await
        }
        "jvm_debug_get_thread_dump" => {
            s.dumps(
                num("count", 1)?,
                num("interval", 1000)? as u64,
                i.args["includeExtended"].as_bool().unwrap_or(true),
                &i.budget,
            )
            .await
        }
        _ => unreachable!(),
    }
}
