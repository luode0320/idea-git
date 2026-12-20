use crate::state::AppState;
use ide_command::desktop_command;
use ide_core::{IdeEvent, IdeResult};
use tauri::State;

/// 设置 › SSH 配置：把全局设置里当前的 SSH 配置同步给 `state.ssh`。
pub(crate) fn apply_ssh_settings(state: &AppState) {
    state.ssh.set_configs(state.global_settings.effective().ssh.configs);
}

/// 应答 `IdeEvent::Askpass` 弹窗（`None` 表示取消），并通知每个窗口该提示已关闭。
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn ssh_askpass_answer(state: State<'_, AppState>, id: u64, answer: Option<String>, remember: bool) {
    if let Some(server) = &state._askpass {
        server.answer(id, answer, remember);
    }
    state.sink.emit(IdeEvent::AskpassDone { id });
}

/// 设置 › Git › 已保存凭据：每条记录的 `scheme://host`。
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn git_credentials(_state: State<'_, AppState>) -> Vec<String> {
    ide_ssh::git_creds::get().map(|s| s.list()).unwrap_or_default()
}

/// 忘记 `key` 对应的凭据（一条 `git_credentials` 记录）。
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn git_credential_forget(_state: State<'_, AppState>, key: String) {
    if let Some(store) = ide_ssh::git_creds::get() {
        store.forget(&key);
    }
}

/// 工具 › 启动 SSH 会话：用内置客户端在终端标签里打开配置 `id` 的 shell，
/// 凭据取配置里保存的密码、密钥或 agent。
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn ssh_open_terminal(
    window: tauri::Window,
    state: State<'_, AppState>,
    id: String,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
    on_output: tauri::ipc::Channel<String>,
) -> IdeResult<ide_terminal::TerminalInfo> {
    let host = state.host.clone();
    ide_host::ops::term::spawn_ssh(
        &host,
        window.label(),
        &id,
        cwd.as_deref(),
        cols,
        rows,
        std::sync::Arc::new(move |chunk| {
            let _ = on_output.send(chunk);
        }),
    )
    .await
}

ide_command::desktop_domain!(git_credential_forget, git_credentials, ssh_askpass_answer, ssh_open_terminal,);
