use super::{Invocation, Registry};
use crate::schema::{Access, boolean, strings, tool};
use anyhow::Result;
use serde_json::Value;

pub(super) fn register(registry: &mut Registry) {
    registry.asynchronous(
        tool("convert_java_to_kotlin","Convert Java sources in one Kotlin-enabled module. Verify the proposed Kotlin and caller changes before replacing Java files.")
            .req("file_paths",strings(),"Existing project-relative Java files from the same module.")
            .opt("fix_external_usages",boolean(),"Update resolved external usages and report affected files. Defaults to true.")
            .access(Access::Execute),
        convert
    );
}

async fn convert(i: Invocation) -> Result<Value> {
    let request = serde_json::from_value(i.args)?;
    rivo_j2k::convert(
        i.workspace.project.clone(),
        i.workspace.index.clone(),
        request,
        i.budget,
    )
    .await
}
