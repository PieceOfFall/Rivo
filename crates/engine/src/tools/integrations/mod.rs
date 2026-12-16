//! Host integrations. Air connections belong to the caller, not the project.
use super::{Invocation, Registry};
use crate::schema::{Access, string, tool};
use anyhow::{Context, Result};
use serde_json::{Value, json};

pub(super) fn register(registry: &mut Registry) {
    registry.blocking(
        tool(
            "air_set_session_title",
            "Set a title for this private Air session, up to 256 characters.",
        )
        .req(
            "title",
            string(),
            "A concise title for the current session.",
        ),
        set_title,
    );
    registry.blocking(
        tool(
            "get_chrome_connect_cli",
            "Locate the optional chrome-devtools executable.",
        )
        .access(Access::Execute),
        |_| Ok(json!({"executable":rivo_toolchain::chrome::executable()?})),
    );
    registry.blocking(tool("prepare_chrome_auto_connect","Return candidate user data directories for chrome-devtools --autoConnect. Does not open a browser.")
        .access(Access::Execute),|_|Ok(json!({"candidates":rivo_toolchain::chrome::candidates()?})));
}

fn set_title(i: Invocation) -> Result<Value> {
    let sink = i
        .session
        .air_title
        .context("This tool requires a private Air session connection")?;
    let text = crate::string(&i.args, "title")?
        .chars()
        .take(256)
        .collect::<String>();
    sink.send(text).context("Private Air session is closed")?;
    Ok("OK".into())
}
