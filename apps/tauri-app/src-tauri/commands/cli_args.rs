use crate::state::CliArgsState;
use serde::Serialize;
use std::sync::Mutex;
use tauri::{command, State};

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliPending {
    pub open_path: Option<String>,
    pub new_project: bool,
}

/// Take (consume) the launch arguments parsed at process start. The
/// frontend calls this once during init; desktop-entry actions
/// (`--new-project`, `--open-file %F`) and positional paths land here.
#[command]
pub async fn cli_take_pending(state: State<'_, Mutex<CliArgsState>>) -> Result<CliPending, String> {
    let mut s = state.lock().map_err(|e| e.to_string())?;
    Ok(CliPending {
        open_path: s.open_path.take(),
        new_project: std::mem::take(&mut s.new_project),
    })
}
