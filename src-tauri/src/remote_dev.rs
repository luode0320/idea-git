//! Remote development (client side): a window whose project lives on another
//! machine. The backend there is `gitidea-server`, started over SSH; the
//! frontend's remote-capable commands go through [`remote_invoke`] instead of
//! running locally.

use crate::events::TauriSink;
use crate::state::AppState;
use ide_command::desktop_command;
use ide_core::{EventSink, IdeError, IdeResult};
use ide_host::rpc::{ChannelMessage, EventMessage, Invoke, RemoteIdlePolicy, ServerInfo};
use ide_jsonrpc::{Handler, Peer};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, Window};

/// Browse before connecting, using the desktop's SSH configuration even in a remote window.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn remote_bootstrap_list(
    state: State<'_, AppState>,
    ssh: String,
    path: String,
) -> IdeResult<Vec<ide_ssh::RemoteEntry>> {
    crate::commands::ssh::apply_ssh_settings(&state);
    let session = state.ssh.session(&ssh).await?;
    let path = if path.trim().is_empty() { "~" } else { path.trim() };
    ide_remote::server::list_dir(&session, path).await
}

/// Where a remote project lives and how the server there is reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RemoteTarget {
    /// The host of SSH configuration `config`.
    Ssh { config: String },
    /// A WSL distribution on this machine (not available in this build).
    Wsl { distro: String },
    /// The dev container of local folder `folder` (not available in this build).
    DevContainer { folder: String, config: String },
}

/// The window name a desktop window's connection uses on the server.
pub(crate) const SERVER_WINDOW: &str = "main";

/// Where [`remote_connect`] is (`fraction`: 0..1 of an upload).
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum RemoteStage {
    Connecting,
    Container,
    Checking,
    Downloading,
    Uploading,
    Starting,
    Opening,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProgress {
    pub stage: RemoteStage,
    pub fraction: Option<f64>,
}

pub(crate) type Progress = dyn Fn(RemoteStage, Option<f64>) + Send + Sync;

/// A value for one streaming argument of a remote command (`data`: JSON text).
#[derive(Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ChannelFrame {
    pub id: u64,
    pub data: String,
}

#[derive(Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteProject {
    pub target: RemoteTarget,
    pub root: String,
    /// `user@host:port` of the SSH configuration.
    pub host: String,
    pub server_version: String,
    pub os: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_policy: Option<RemoteIdlePolicy>,
    /// Commands routed to the server (the rest run locally).
    pub commands: Vec<String>,
    pub project: ide_host::ops::project::ProjectInfo,
}

/// Where the values of one streaming argument go.
pub(crate) type ChannelTarget = Arc<dyn Fn(Value) + Send + Sync>;
type Channels = Arc<Mutex<HashMap<u64, ChannelTarget>>>;

/// A short buffer of the server's stderr, for connection errors.
#[derive(Clone, Default)]
pub struct Tail(Arc<Mutex<String>>);

impl Tail {
    pub fn push(&self, line: String) {
        let mut text = self.0.lock();
        if text.len() < 8192 {
            text.push_str(&line);
            text.push('\n');
        }
    }

    pub fn text(&self) -> String {
        self.0.lock().trim().to_owned()
    }
}

pub struct Connection {
    pub peer: Peer,
    stopping: AtomicBool,
    taken_over: Arc<AtomicBool>,
    idle_policy: Option<RemoteIdlePolicy>,
    pub target: RemoteTarget,
    pub root: String,
    pub host: String,
    /// The server's `std::env::consts::OS`: where the project's commands run.
    pub os: String,
    pub commands: Vec<String>,
    channels: Channels,
    next_channel: AtomicU64,
    /// Keeps the SSH connection alive.
    session: Option<Arc<ide_ssh::Session>>,
}

#[derive(Default)]
pub struct Connections {
    windows: Mutex<HashMap<String, Arc<Connection>>>,
    /// The connect attempt allowed to publish for each window.
    attempts: Mutex<HashMap<String, u64>>,
}

impl Connection {
    pub(crate) fn snapshot(&self) -> RemoteSession {
        RemoteSession {
            target: self.target.clone(),
            root: self.root.clone(),
            host: self.host.clone(),
            os: self.os.clone(),
            commands: self.commands.clone(),
            idle_policy: self.idle_policy,
            taken_over: self.taken_over.load(Ordering::Acquire),
        }
    }

    /// Commands of a remote window that run on this machine follow this machine's decision
    /// about the remote project, never the server's.
    pub fn authorize(
        &self,
        trust: &ide_host::trust::TrustStore,
        class: ide_host::catalogue::TrustClass,
    ) -> IdeResult<()> {
        if class == ide_host::catalogue::TrustClass::Always || self.trusted_here(trust) == Some(true) {
            Ok(())
        } else {
            Err(IdeError::unavailable("Project is in Restricted Mode"))
        }
    }

    /// This machine's decision about the project (`None`: none yet).
    pub fn trusted_here(&self, trust: &ide_host::trust::TrustStore) -> Option<bool> {
        trust.remote_decision(&self.target_key(), &self.root).ok().flatten()
    }

    /// The target of this project's decisions on this machine, as JSON.
    fn target_key(&self) -> String {
        serde_json::to_string(&self.target).unwrap_or_default()
    }

    /// A connection-wide id for a streaming argument whose values go to `target`.
    pub(crate) fn open_channel(&self, target: ChannelTarget) -> u64 {
        let id = self.next_channel.fetch_add(1, Ordering::Relaxed);
        self.channels.lock().insert(id, target);
        id
    }
}

impl Connections {
    pub fn get(&self, window: &str) -> Option<Arc<Connection>> {
        self.windows.lock().get(window).cloned()
    }

    /// The window connected to folder `root` of `target`.
    pub fn window_of(&self, target: &RemoteTarget, root: &str) -> Option<String> {
        let root = root.trim_end_matches('/');
        self.windows
            .lock()
            .iter()
            .find(|(_, c)| c.target == *target && c.root.trim_end_matches('/') == root)
            .map(|(label, _)| label.clone())
    }

    /// Starts a connect for `window`. An older attempt can no longer publish.
    pub fn begin(&self, window: &str) -> u64 {
        let mut attempts = self.attempts.lock();
        let next = attempts.get(window).copied().unwrap_or(0).wrapping_add(1);
        attempts.insert(window.to_owned(), next);
        next
    }

    /// Installs `connection` when `attempt` is still the one [`Self::begin`] returned for `window`.
    pub fn publish(&self, window: &str, attempt: u64, connection: Arc<Connection>) -> bool {
        let attempts = self.attempts.lock();
        if attempts.get(window).copied() != Some(attempt) {
            return false;
        }
        if let Some(old) = self.windows.lock().insert(window.to_owned(), connection) {
            old.peer.kill();
        }
        true
    }

    /// Invalidates an in-flight connect attempt without dropping an already-active connection.
    pub fn cancel(&self, window: &str) {
        self.begin(window);
    }

    pub fn disconnect(&self, window: &str) {
        self.begin(window);
        if let Some(c) = self.windows.lock().remove(window) {
            c.peer.kill();
        }
    }
}

struct ClientHandler {
    app: AppHandle,
    window: String,
    channels: Channels,
    connection: Arc<std::sync::OnceLock<std::sync::Weak<Connection>>>,
    taken_over: Arc<AtomicBool>,
}

impl ClientHandler {
    fn deliver(&self, m: EventMessage) {
        TauriSink { app: self.app.clone(), window: Some(self.window.clone()) }.emit(m.event);
    }

    fn trusted(&self) -> bool {
        self.connection
            .get()
            .and_then(std::sync::Weak::upgrade)
            .is_some_and(|c| c.trusted_here(&self.app.state::<AppState>().host.trust) == Some(true))
    }
}

impl Handler for ClientHandler {
    fn trace_payloads(&self) -> bool {
        false
    }

    fn on_notification(&self, method: &str, params: Value) {
        match method {
            "event" => match serde_json::from_value::<EventMessage>(params) {
                Ok(m) => {
                    if ide_host::rpc::client_accepts(&m.event, self.trusted()) {
                        self.deliver(m);
                    }
                }
                Err(e) => tracing::warn!("remote event: {e}"),
            },
            "channel" => match serde_json::from_value::<ChannelMessage>(params) {
                Ok(m) => {
                    let channel = self.channels.lock().get(&m.id).cloned();
                    if let Some(target) = channel {
                        target(m.data);
                    }
                }
                Err(e) => tracing::warn!("remote channel: {e}"),
            },
            _ => {}
        }
    }

    fn on_request(&self, method: &str, _params: Value) -> Result<Value, (i64, String)> {
        match method {
            ide_host::rpc::SESSION_REPLACED => {
                self.taken_over.store(true, Ordering::Release);
                Ok(Value::Null)
            }
            _ => Err((ide_jsonrpc::codes::METHOD_NOT_FOUND, format!("unhandled method {method}"))),
        }
    }
}

/// A value for `path` under the server's home.
fn server_path(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && !path.contains('\\')
}

async fn attach_ssh(session: &ide_ssh::Session, bin: &str, handler: Arc<dyn Handler>, tail: Tail) -> IdeResult<Peer> {
    let stream = session
        .exec_stream(&format!("{} --stdio 2>&1", ide_ssh::shell::tilde_quote(bin)))
        .await
        .map_err(|e| IdeError::unavailable(format!("cannot start gitidea-server: {e}")))?;
    let (reader, writer) = tokio::io::split(stream);
    Ok(Peer::connect_with_output(reader, writer, handler, move |line| tail.push(line)))
}

async fn initialize_server(peer: &Peer, client: &str, tail: &Tail) -> IdeResult<ServerInfo> {
    let with_output = |e: IdeError| match tail.text() {
        t if t.is_empty() => e,
        t => IdeError::unavailable(format!("{}: {t}", e.message)),
    };
    let info: ServerInfo = peer
        .request(
            "initialize",
            serde_json::json!({ "version": ide_host::rpc::PROTOCOL_VERSION, "client": client }),
            None,
        )
        .await
        .map_err(|e| with_output(ide_host::rpc::error_from_reply(e)))?;
    if info.protocol != ide_host::rpc::PROTOCOL_VERSION {
        return Err(IdeError::unavailable(format!(
            "gitidea-server {} speaks protocol {}, this app {}",
            info.version,
            info.protocol,
            ide_host::rpc::PROTOCOL_VERSION
        )));
    }
    Ok(info)
}

async fn invoke_reply(peer: &Peer, call: Invoke, _snapshot_timeout: Duration) -> IdeResult<Value> {
    let reply = peer.request::<_, Value>("invoke", &call, None);
    reply.await.map_err(ide_host::rpc::error_from_reply)
}

/// File › Remote Development: opens `path` on `target` (an SSH host) in this window
/// (installs / starts the server as needed).
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn remote_connect(
    window: Window,
    state: State<'_, AppState>,
    target: RemoteTarget,
    path: String,
    _replace: bool,
    on_progress: Channel<RemoteProgress>,
) -> IdeResult<RemoteProject> {
    let progress: Arc<Progress> = Arc::new(move |stage, fraction| {
        let _ = on_progress.send(RemoteProgress { stage, fraction });
    });
    progress(RemoteStage::Connecting, None);
    let label = AppState::owner_window(window.label()).to_owned();
    let attempt = state.remote_dev.begin(&label);
    let channels: Channels = Arc::default();
    let connection_slot: Arc<std::sync::OnceLock<std::sync::Weak<Connection>>> = Arc::default();
    let taken_over = Arc::new(AtomicBool::new(false));
    let handler = Arc::new(ClientHandler {
        app: window.app_handle().clone(),
        window: label.clone(),
        channels: channels.clone(),
        connection: connection_slot.clone(),
        taken_over: taken_over.clone(),
    });
    let tail = Tail::default();
    let RemoteTarget::Ssh { config } = &target else {
        return Err(IdeError::unavailable("Only SSH remote development is available in this build"));
    };
    crate::commands::ssh::apply_ssh_settings(&state);
    let config = state.ssh.config(config)?;
    let session = state.ssh.session(&config.id).await?;
    let host = config.label();
    progress(RemoteStage::Checking, None);
    let progress_upload: Arc<Progress> = progress.clone();
    let resource_dir = tauri::Manager::path(&state.app).resource_dir().ok();
    let bin = ide_remote::server::ensure_server(
        &session,
        env!("CARGO_PKG_VERSION"),
        &move |fraction| {
            progress_upload(RemoteStage::Uploading, Some(fraction));
        },
        resource_dir.as_deref(),
    )
    .await?;
    progress(RemoteStage::Starting, None);
    let peer = attach_ssh(&session, &bin, handler, tail.clone()).await?;
    let client = format!("gitidea-{label}");
    let info = match initialize_server(&peer, &client, &tail).await {
        Ok(info) => info,
        Err(e) => {
            peer.kill();
            return Err(e);
        }
    };
    let commands: Vec<String> =
        ide_host::rpc::Dispatcher::standard().commands().into_iter().map(str::to_owned).collect();
    let root = if path.trim().is_empty() || path.trim() == "~" {
        info.home.clone()
    } else if let Some(rest) = path.trim().strip_prefix("~/") {
        format!("{}/{rest}", info.home.trim_end_matches('/'))
    } else {
        path.trim().to_owned()
    };
    progress(RemoteStage::Opening, None);
    let call =
        Invoke { window: SERVER_WINDOW.into(), cmd: "open_project".into(), args: serde_json::json!({ "path": root }) };
    let project: ide_host::ops::project::ProjectInfo = match peer.request::<_, _>("invoke", &call, None).await {
        Ok(project) => project,
        Err(e) => {
            peer.kill();
            return Err(ide_host::rpc::error_from_reply(e));
        }
    };
    let root = serde_json::to_value(&project.root).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or(root);
    if !server_path(&root) {
        peer.kill();
        return Err(IdeError::invalid(format!("gitidea-server opened an unexpected project folder: {root}")));
    }
    let connection = Arc::new(Connection {
        peer: peer.clone(),
        stopping: AtomicBool::new(false),
        taken_over: taken_over.clone(),
        idle_policy: info.idle_policy,
        target: target.clone(),
        root: root.clone(),
        host: host.clone(),
        os: info.os.clone(),
        commands: commands.clone(),
        channels,
        next_channel: AtomicU64::new(1),
        session: Some(session),
    });
    let _ = connection_slot.set(Arc::downgrade(&connection));
    if !state.remote_dev.publish(&label, attempt, connection.clone()) {
        connection.peer.kill();
        return Err(IdeError::cancelled());
    }
    let _ = window.set_title(&format!("{} [{}]", project.display_name, host));
    state.close_project(&label);
    let weak = Arc::downgrade(&connection);
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        peer.closed().await;
        let Some(connection) = weak.upgrade() else { return };
        let current = app.state::<AppState>().remote_dev.get(&label);
        if current.is_some_and(|c| Arc::ptr_eq(&c, &connection))
            && (!connection.stopping.load(Ordering::Acquire) || taken_over.load(Ordering::Acquire))
        {
            let taken_over = taken_over.load(Ordering::Acquire);
            TauriSink { app: app.clone(), window: Some(label.clone()) }.emit(
                ide_core::IdeEvent::RemoteConnectionLost {
                    host: connection.host.clone(),
                    taken_over,
                    oom_message: None,
                    oom_config_path: None,
                },
            );
        }
    });
    Ok(RemoteProject {
        target,
        root,
        host,
        server_version: info.version,
        os: info.os,
        idle_policy: info.idle_policy,
        commands,
        project,
    })
}

#[derive(Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSession {
    pub target: RemoteTarget,
    pub root: String,
    pub host: String,
    /// `linux`, `macos` or `windows`: the OS the project's commands run on.
    pub os: String,
    pub commands: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_policy: Option<RemoteIdlePolicy>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub taken_over: bool,
}

fn connection(window: &Window, state: &AppState) -> IdeResult<Arc<Connection>> {
    state
        .remote_dev
        .get(AppState::owner_window(window.label()))
        .ok_or_else(|| IdeError::unavailable("this window is not connected to a remote host"))
}

/// The remote session of this window (a settings window: its parent's), if any.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn remote_current(window: Window, state: State<'_, AppState>) -> Option<RemoteSession> {
    let c = state.remote_dev.get(AppState::owner_window(window.label()))?;
    Some(c.snapshot())
}

/// This machine's trust decision for the window's remote project.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn remote_trust_status(window: Window, state: State<'_, AppState>) -> IdeResult<ide_host::trust::TrustStatus> {
    let c = connection(&window, &state)?;
    let decision = c.trusted_here(&state.host.trust);
    Ok(ide_host::trust::TrustStatus {
        root: c.root.clone().into(),
        trusted: decision == Some(true),
        decided: decision.is_some(),
    })
}

/// Records the user's trust decision for the window's remote project on this machine.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn remote_trust_set(window: Window, state: State<'_, AppState>, trusted: bool, folder: bool) -> IdeResult<()> {
    let c = connection(&window, &state)?;
    state.host.trust.decide_remote(&c.target_key(), &c.root, trusted, folder)
}

/// Forgets a trusted folder of the window's remote host on this machine.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn remote_trust_remove_location(window: Window, state: State<'_, AppState>, folder: String) -> IdeResult<()> {
    let c = connection(&window, &state)?;
    state.host.trust.remove_remote_location(&c.target_key(), &folder)
}

/// Cancels an in-flight `remote_connect` attempt without dropping an already-active remote session.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn remote_cancel_connect(window: Window, state: State<'_, AppState>) {
    state.remote_dev.cancel(AppState::owner_window(window.label()));
}

#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub fn remote_disconnect(window: Window, state: State<'_, AppState>) {
    state.remote_dev.disconnect(AppState::owner_window(window.label()));
}

/// Stops this window's remote project on its `gitidea-server`, then disconnects.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn remote_stop_backend(window: Window, state: State<'_, AppState>) -> IdeResult<()> {
    let label = AppState::owner_window(window.label()).to_owned();
    let c = connection(&window, &state)?;
    if c.stopping.swap(true, Ordering::AcqRel) {
        return Err(IdeError::unavailable("The remote backend is already stopping"));
    }
    let result =
        tokio::time::timeout(Duration::from_secs(10), c.peer.request::<_, Value>("shutdown", Value::Null, None))
            .await
            .map_err(|_| IdeError::unavailable("The remote backend did not respond to the shutdown request"))
            .and_then(|reply| reply.map_err(ide_host::rpc::error_from_reply));
    if result.is_err() {
        c.stopping.store(false, Ordering::Release);
    }
    result?;
    {
        let mut connections = state.remote_dev.windows.lock();
        if connections.get(&label).is_some_and(|current| Arc::ptr_eq(current, &c)) {
            connections.remove(&label);
        }
    }
    c.peer.kill();
    Ok(())
}

/// One file of a [`remote_download_local`] transfer starting: `done` of `total` files are finished.
#[derive(Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub path: String,
    pub done: u32,
    pub total: u32,
}

/// The project view's Download to…: remote files and folders of this window's project into the
/// local folder `target`, each under its own name. Like Remote Host › Download to…, nothing is
/// written outside `target`, even through a local symlink inside it.
#[desktop_command(trust = trusted)]
#[tauri::command]
#[specta::specta]
pub async fn remote_download_local(
    window: Window,
    state: State<'_, AppState>,
    paths: Vec<String>,
    target: std::path::PathBuf,
    request: ide_core::RequestId,
    on_progress: Channel<DownloadProgress>,
) -> IdeResult<ide_remote::TransferReport> {
    let label = AppState::owner_window(window.label());
    let c = state.remote_dev.get(label).ok_or_else(|| IdeError::unavailable("Remote project is disconnected"))?;
    let Some(session) = c.session.clone() else {
        return Err(IdeError::unavailable("Downloading files is not supported in this project"));
    };
    let cancel = state.host.begin_request(request);
    let result = async {
        let fs = ide_ssh::RemoteFs::new(session.sftp().await?);
        let mut progress = |path: &str, done: usize, total: usize| {
            let _ =
                on_progress.send(DownloadProgress { path: path.to_owned(), done: done as u32, total: total as u32 });
        };
        let result = ide_remote::download::download_into(&fs, &paths, &target, &cancel, &mut progress).await;
        fs.close().await;
        result
    }
    .await;
    state.host.end_request(request);
    result
}

/// Runs a command on the window's remote server; `args` and the result are JSON
/// text. Streaming arguments are `{ "$channel": id }`; their values arrive on
/// `on_channel` tagged with the id.
#[desktop_command(trust = always)]
#[tauri::command]
#[specta::specta]
pub async fn remote_invoke(
    window: Window,
    state: State<'_, AppState>,
    cmd: String,
    args: String,
    on_channel: Channel<ChannelFrame>,
) -> IdeResult<String> {
    let mut args: Value = serde_json::from_str(&args).map_err(|e| IdeError::invalid(format!("arguments: {e}")))?;
    let label = AppState::owner_window(window.label()).to_owned();
    let c = state
        .remote_dev
        .get(&label)
        .ok_or_else(|| IdeError::unavailable("this window is not connected to a remote host"))?;
    if let Value::Object(map) = &mut args {
        for (_name, v) in map {
            if let Some(id) = v.get("$channel").and_then(Value::as_u64) {
                let channel = on_channel.clone();
                let own = c.open_channel(Arc::new(move |data: Value| {
                    let _ = channel.send(ChannelFrame { id, data: data.to_string() });
                }));
                *v = serde_json::json!({ "$channel": own });
            }
        }
    }
    let call = Invoke { window: SERVER_WINDOW.into(), cmd, args };
    let value = invoke_reply(&c.peer, call, Duration::from_secs(30)).await?;
    serde_json::to_string(&value).map_err(|e| IdeError::internal(e.to_string()))
}

ide_command::desktop_domain!(
    remote_bootstrap_list,
    remote_cancel_connect,
    remote_connect,
    remote_current,
    remote_disconnect,
    remote_download_local,
    remote_invoke,
    remote_stop_backend,
    remote_trust_remove_location,
    remote_trust_set,
    remote_trust_status,
);
