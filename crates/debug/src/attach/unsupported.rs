//! Fallback for platforms whose local PID ownership and socket-table checks
//! are not implemented yet (for example Windows).
use anyhow::Result;
use rivo_core::Project;

pub(super) fn endpoint(_project: &Project, _pid: u32) -> Result<u16> {
    anyhow::bail!(
        "Local PID ownership checks are currently available on Linux and macOS only. Use xdebug_start_debugger_session to launch a project instead."
    )
}
