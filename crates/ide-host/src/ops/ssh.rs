//! SSH 配置命令：桌面外壳的 IPC 命令与远程服务共用。
//! 远程窗口由服务器发起连接，因此信任的主机密钥与保存的密码都归服务器的
//! [`ide_ssh::SshManager`] 所有，而不是桌面端的那一份。
use crate::Host;
use ide_command::command;
use ide_core::event::NotifyLevel;
use ide_core::remote_settings::SshConfiguration;
use ide_core::{IdeEvent, IdeResult};
use serde::{Deserialize, Serialize};
use specta::Type;

/// 设置页「明文密码迁移」可选动作（`DEC-03`：仅保留命令签名，不做任何迁移）。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LegacyPasswordAction {
    /// 把明文密码迁到系统凭据库。
    Migrate,
    /// 保留明文不再提示。
    Keep,
    /// 删除明文密码。
    Delete,
}

/// 测试连接：按 `config` 当前值连接（未必已保存）。
#[command(trust = always)]
pub async fn ssh_test(host: &Host, config: SshConfiguration, secret: Option<String>) -> IdeResult<String> {
    host.ssh.test(&config, secret).await
}

/// 记住配置 `id` 的密码或口令（`None` 表示忘记）。
#[command(trust = always)]
pub fn ssh_set_secret(host: &Host, window: &str, id: String, secret: Option<String>, save: bool) {
    if let Err(e) = host.ssh.set_secret(&id, secret, save) {
        host.window_sink(window).emit(IdeEvent::Notify {
            level: NotifyLevel::Warning,
            title: "Could not save credential".into(),
            body: Some(e.message),
        });
    }
}

/// 返回 `Some` 表示本机仍有明文遗留凭据（`DEC-03`：当前始终返回 `None`）。
#[command(trust = always)]
pub async fn ssh_legacy_passwords(_host: &Host, _action: LegacyPasswordAction) -> IdeResult<Option<String>> {
    Ok(None)
}

/// `key` 下是否已保存密码（部署服务器的凭据键）。
#[command(trust = always)]
pub fn ssh_password_saved(host: &Host, key: String) -> bool {
    host.ssh.password_saved(&key)
}

/// 用配置 `id` 连接前是否还需要先填密码。
#[command(trust = always)]
pub fn ssh_needs_secret(host: &Host, id: String) -> IdeResult<bool> {
    Ok(host.ssh.needs_secret(&host.ssh.config(&id)?))
}

/// 信任配置 `id` 上次连接失败时的主机密钥。
#[command(trust = always)]
pub async fn ssh_trust_host(host: &Host, id: String) -> IdeResult<()> {
    host.ssh.trust_host(&id).await
}

ide_command::domain!(
    ssh:
    ssh_legacy_passwords,
    ssh_needs_secret,
    ssh_password_saved,
    ssh_set_secret,
    ssh_test,
    ssh_trust_host,
);
