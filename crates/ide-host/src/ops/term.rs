use super::{Channel, Emit};
use crate::Host;
use ide_command::command;
use ide_core::{IdeResult, TerminalId};
use ide_terminal::{TerminalAttach, TerminalInfo, TerminalOptions, TerminalSessionInfo};

/// 异步启动以避开主线程：fork 整个 IDE 进程再启动 shell 需要数十毫秒，放在主线程会冻结界面。
#[command(trust = always)]
pub async fn term_spawn(
    host: &Host,
    window: &str,
    mut options: TerminalOptions,
    on_output: Channel<String>,
) -> IdeResult<TerminalInfo> {
    apply_output_rate(host, window);
    if !host.project(window).is_ok_and(|p| p.is_trusted()) {
        // 项目级终端设置可能让标签页恢复时自动执行命令，因此受限模式下回退到全局设置。
        let global = host.global_settings.effective().terminal;
        options.shell = None;
        options.args.clear();
        options.env = global.env;
    }
    let (shell, args) = ide_terminal::resolve_shell(options.shell.as_deref(), &options.args);
    options.shell = Some(shell.clone());
    options.args = args;
    let info = host.terminals.spawn(
        options,
        (host.terminal_key(window), host.owner_window(window).to_owned()),
        host.window_sink(window),
        Box::new(move |chunk| {
            let _ = on_output.send(chunk);
        }),
        None,
    )?;
    announce_terminal(host, window, &info);
    Ok(info)
}

/// 通知项目的其他窗口：本窗口打开了一个终端，使它们同步显示。
fn announce_terminal(host: &Host, window: &str, info: &TerminalInfo) {
    if let Ok(project) = host.project(window) {
        project.views.emit_except(
            host.owner_window(window),
            ide_core::IdeEvent::TerminalOpened { terminal: info.id, title: info.title.clone() },
        );
    }
}

/// 设置里的 Max FPS 也会限制终端与运行控制台输出泵的刷新频率：在会话启动和设置变更时
/// 从窗口的有效设置中应用；该频率是进程级的，最后一个应用它的窗口生效。
pub(crate) fn apply_output_rate(host: &Host, window: &str) {
    let terminal = match host.project(window) {
        Ok(project) => project.settings.effective().terminal,
        Err(_) => host.global_settings.effective().terminal,
    };
    ide_core::output_rate::set_max_fps(&terminal.max_fps);
}

#[command(trust = always)]
pub fn term_write(host: &Host, id: TerminalId, data: String) -> IdeResult<()> {
    host.terminals.write(id, &data)
}

#[command(trust = always)]
pub fn term_resize(host: &Host, id: TerminalId, cols: u16, rows: u16) -> IdeResult<()> {
    host.terminals.resize(id, cols, rows)
}

#[command(trust = always)]
pub fn term_kill(host: &Host, id: TerminalId) -> IdeResult<()> {
    host.terminals.kill(id)
}

/// 本窗口因为离开项目而停止显示终端 `id`：除非该项目仍在其他窗口打开并可继续显示它，
/// 否则终端会结束。调用时该窗口可能已经显示另一个项目或没有项目。
#[command(trust = always)]
pub fn term_release(host: &Host, window: &str, id: TerminalId) -> IdeResult<()> {
    let owner = host.owner_window(window);
    let shared = host.terminals.key_of(id).is_some_and(|key| {
        host.projects().iter().any(|p| p.views.key() == key && p.views.windows().iter().any(|w| w != owner))
    });
    if shared {
        host.terminals.drop_viewer_of(id, owner);
        Ok(())
    } else {
        host.terminals.kill(id)
    }
}

/// 本窗口项目的活动终端会话（包括该项目全部窗口的），用于重连后的重新挂载，
/// 以及显示其他窗口打开的终端。
#[command(trust = always)]
pub async fn term_list(host: &Host, window: &str) -> Vec<TerminalSessionInfo> {
    host.terminals.list_key(&host.terminal_key(window), host.owner_window(window))
}

/// 重新挂载到已有终端会话 `id`，返回其已缓冲的输出，并把后续数据块持续推送给 `on_output`。
#[command(trust = always)]
pub async fn term_attach(
    host: &Host,
    window: &str,
    id: TerminalId,
    cols: u16,
    rows: u16,
    on_output: Channel<String>,
) -> IdeResult<TerminalAttach> {
    host.terminals.reattach(
        id,
        &host.terminal_key(window),
        host.owner_window(window),
        cols,
        rows,
        host.window_sink(window),
        Box::new(move |chunk| {
            let _ = on_output.send(chunk);
        }),
    )
}

/// Tools › Start SSH Session：在 SSH 配置 `id` 上打开登录 shell，由内置客户端用配置里
/// 保存的密码、密钥或 agent 连接；带 `cwd` 时从该远程目录启动。
pub async fn spawn_ssh(
    host: &Host,
    window: &str,
    id: &str,
    cwd: Option<&str>,
    cols: u16,
    rows: u16,
    on_output: Emit<String>,
) -> IdeResult<TerminalInfo> {
    let config = host.ssh.config(id)?;
    if config.host.trim().is_empty() {
        return Err(ide_core::IdeError::invalid(format!("SSH configuration {} has no host", config.name)));
    }
    let size = (if cols == 0 { 80 } else { cols }, if rows == 0 { 24 } else { rows });
    let session = host.ssh.session(id).await?;
    let (feed, output) = ide_terminal::feed();
    let out = feed.clone();
    let process = session
        .spawn(
            &ssh_shell_command(cwd),
            Some(size),
            Box::new(move |chunk| match chunk {
                ide_ssh::Output::Stdout(data) | ide_ssh::Output::Stderr(data) => out.output(data),
            }),
        )
        .await?;
    let exit = process.exit_status();
    let (input, mut inputs) = tokio::sync::mpsc::unbounded_channel();
    host.runtime.spawn(async move {
        let p = process;
        while let Some(op) = inputs.recv().await {
            let result = match op {
                SshInput::Data(data) => p.write(&data).await,
                SshInput::Resize(cols, rows) => p.resize(cols, rows).await,
                SshInput::Close => {
                    p.close().await;
                    break;
                }
            };
            if let Err(e) = result {
                tracing::debug!("ssh terminal: {e}");
            }
        }
    });
    host.runtime.spawn(async move {
        let code = exit.await;
        feed.exited(code.and_then(|c| i32::try_from(c).ok()));
    });
    let title = if config.name.trim().is_empty() { config.label() } else { config.name.clone() };
    let info = host.terminals.attach(
        title,
        size,
        Box::new(SshTerminal(input)),
        output,
        (host.terminal_key(window), host.owner_window(window).to_owned()),
        host.window_sink(window),
        Box::new(move |chunk| on_output(chunk)),
    )?;
    announce_terminal(host, window, &info);
    Ok(info)
}

/// SSH 终端的 exec 命令：空串表示账号默认 shell；带 `cwd` 时先 `cd` 再替换为登录 shell，
/// `cd` 失败会打印错误并留在 home 目录。
fn ssh_shell_command(cwd: Option<&str>) -> String {
    match cwd.map(str::trim).filter(|d| !d.is_empty()) {
        None => String::new(),
        Some(dir) => format!("cd -- {}; exec \"${{SHELL:-/bin/sh}}\" -l", ide_ssh::shell::tilde_quote(dir)),
    }
}

enum SshInput {
    Data(Vec<u8>),
    Resize(u16, u16),
    Close,
}

/// SSH shell 的输入：由单个任务按顺序发送。
struct SshTerminal(tokio::sync::mpsc::UnboundedSender<SshInput>);

impl ide_terminal::TerminalChannel for SshTerminal {
    fn write(&self, data: &[u8]) -> IdeResult<()> {
        self.0.send(SshInput::Data(data.to_vec())).map_err(|_| ide_core::IdeError::invalid("the SSH session has ended"))
    }

    fn resize(&self, cols: u16, rows: u16) -> IdeResult<()> {
        let _ = self.0.send(SshInput::Resize(cols, rows));
        Ok(())
    }

    fn close(&self) {
        let _ = self.0.send(SshInput::Close);
    }
}

/// 会话是否正在运行某条命令（关闭其标签页前需要询问）。异步只是为了不占用主线程：
/// 它需要一次 `tcgetpgrp` 或进程快照。
#[command(trust = always)]
pub async fn term_is_busy(host: &Host, id: TerminalId) -> IdeResult<bool> {
    host.terminals.is_busy(id)
}

/// 当设置里的 Shell 路径为空时使用的 shell。
#[command(trust = always)]
pub fn term_default_shell() -> String {
    ide_terminal::default_shell_path()
}

/// 已安装的 shell，用于终端的「新建预定义会话」菜单。
#[command(trust = always)]
pub fn term_available_shells() -> Vec<String> {
    ide_terminal::available_shells()
}

ide_command::domain!(
    term:
    term_attach,
    term_available_shells,
    term_default_shell,
    term_is_busy,
    term_kill,
    term_list,
    term_release,
    term_resize,
    term_spawn,
    term_write,
);
