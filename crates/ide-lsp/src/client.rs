//! 语言服务器客户端：启动子进程、完成初始化握手、发出请求并读回配对的响应。
//!
//! 读循环在后台任务里跑：服务器在响应之前可能主动发通知或请求（窗口消息、诊断、
//! 能力注册），读循环要跳过这些消息，并把配对的响应交给等待方。

use ide_core::error::ErrorKind;
use ide_core::process;
use ide_core::{IdeError, IdeResult, Location, Pos, Range};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{Mutex as AsyncMutex, oneshot};
use tokio::time::{Duration, timeout};

use crate::jsonrpc::{read_message, write_message};
use crate::types::{Highlight, HighlightKind};
use crate::uri::{path_to_uri, uri_to_path};

/// 单次请求的超时上限：语言服务器首次索引较慢，超时按失败处理，不无限等待。
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// 初始化握手的超时上限：比普通请求宽松，因为服务器此时要加载工作区。
pub const INITIALIZE_TIMEOUT: Duration = Duration::from_secs(30);

/// 关闭时等待服务器按协议自行退出的时间。
pub const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// 等待中的请求：请求标识到应答通道。
#[derive(Default)]
struct Pending {
    map: Mutex<HashMap<i64, oneshot::Sender<Result<Value, Value>>>>,
    next_id: AtomicI64,
}

impl Pending {
    /// 分配一个请求标识。
    fn allocate(&self) -> i64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// 登记等待方。
    fn insert(&self, id: i64, sender: oneshot::Sender<Result<Value, Value>>) {
        self.map.lock().unwrap_or_else(|error| error.into_inner()).insert(id, sender);
    }

    /// 取走等待方；响应到达时调用。
    fn take(&self, id: i64) -> Option<oneshot::Sender<Result<Value, Value>>> {
        self.map.lock().unwrap_or_else(|error| error.into_inner()).remove(&id)
    }

    /// 丢弃等待方：请求失败或超时后不再有响应来配对。
    fn discard(&self, id: i64) {
        self.map.lock().unwrap_or_else(|error| error.into_inner()).remove(&id);
    }
}

/// 一个已初始化的语言服务器连接。
pub struct LanguageServerClient {
    /// 写通道：请求、通知与对服务器主动请求的应答都从这里出去。
    stdin: Arc<AsyncMutex<ChildStdin>>,
    /// 等待中的请求。
    pending: Arc<Pending>,
    /// 子进程句柄：关闭时用来终止进程树。
    child: AsyncMutex<Option<Child>>,
    /// 子进程标识：终止后用来判断进程是否还在。
    pid: Option<u32>,
    /// 初始化握手返回的服务器信息。
    server_info: Value,
}

impl LanguageServerClient {
    /// 启动语言服务器并完成初始化握手。
    ///
    /// [参数] command：可执行文件路径；args：启动参数；root：工作区根目录；
    /// initialization_options：语言配置文件里声明的初始化选项，可为空。
    /// [返回] IdeResult<Self>：握手成功返回可用连接；启动失败或握手超时返回错误。
    /// 最近修改时间：2026-12-18 03:06:40 新增语言服务器客户端启动与握手。
    pub async fn start(
        command: &Path,
        args: &[String],
        root: &Path,
        initialization_options: Option<Value>,
    ) -> IdeResult<Self> {
        // 1. 启动子进程：标准输入输出走管道，标准错误单独排空，避免管道写满把服务器卡住。
        let mut cmd = Command::new(command);
        cmd.args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        process::prepare(cmd.as_std_mut());
        // 让语言服务器自成进程组：Unix 上 `Drop` 与 `shutdown` 调用的 `kill_tree_of` 向 `-pid` 发信号，
        // 不设进程组时信号打不到语言服务器及其子进程，只能靠 `kill_on_drop` 终止本体。
        process::own_group(cmd.as_std_mut());
        let mut child = cmd.spawn().map_err(|error| {
            IdeError::new(ErrorKind::Io, format!("启动语言服务器 {} 失败: {error}", command.display()))
        })?;
        let stdin = child.stdin.take().ok_or_else(|| IdeError::new(ErrorKind::Io, "语言服务器的标准输入不可用"))?;
        let stdout = child.stdout.take().ok_or_else(|| IdeError::new(ErrorKind::Io, "语言服务器的标准输出不可用"))?;
        let stderr = child.stderr.take();
        let pid = child.id();

        let stdin = Arc::new(AsyncMutex::new(stdin));
        let pending = Arc::new(Pending::default());
        spawn_reader(stdout, Arc::clone(&stdin), Arc::clone(&pending));
        if let Some(stderr) = stderr {
            spawn_stderr_reader(stderr);
        }

        let mut client = Self { stdin, pending, child: AsyncMutex::new(Some(child)), pid, server_info: Value::Null };
        client.server_info = client.initialize(root, initialization_options).await?;
        Ok(client)
    }

    /// 初始化握手：发初始化请求，再发初始化完成通知。
    ///
    /// [参数] root：工作区根目录；initialization_options：初始化选项，可为空。
    /// [返回] IdeResult<Value>：初始化请求的结果对象，含服务器信息。
    /// 最近修改时间：2026-12-18 03:06:40 新增语言服务器初始化握手。
    async fn initialize(&self, root: &Path, initialization_options: Option<Value>) -> IdeResult<Value> {
        let root_uri = path_to_uri(root);
        let name = root.file_name().and_then(|value| value.to_str()).unwrap_or("workspace");
        let mut params = json!({
            "processId": std::process::id(),
            "clientInfo": {"name": "GitIDEA", "version": env!("CARGO_PKG_VERSION")},
            "rootUri": root_uri,
            "workspaceFolders": [{"uri": root_uri, "name": name}],
            "capabilities": {
                "general": {"positionEncodings": ["utf-16"]},
                "workspace": {"configuration": false, "workspaceFolders": false},
                "textDocument": {
                    "synchronization": {"dynamicRegistration": false},
                    "definition": {"linkSupport": true},
                    "references": {"dynamicRegistration": false},
                    "documentHighlight": {"dynamicRegistration": false},
                    "publishDiagnostics": {"relatedInformation": false}
                }
            }
        });
        if let Some(options) = initialization_options {
            params["initializationOptions"] = options;
        }
        let result = self.request_with_timeout("initialize", params, INITIALIZE_TIMEOUT).await?;
        self.notify("initialized", json!({})).await?;
        Ok(result)
    }

    /// 发出一个请求并等待配对的响应。
    ///
    /// [参数] method：方法名；params：参数对象。
    /// [返回] IdeResult<Value>：服务器返回的结果；超时或服务器报错时返回错误。
    /// 最近修改时间：2026-12-18 03:06:40 新增语言服务器请求。
    pub async fn request(&self, method: &str, params: Value) -> IdeResult<Value> {
        self.request_with_timeout(method, params, REQUEST_TIMEOUT).await
    }

    /// 发出一个请求并等待配对的响应，超时上限可指定。
    ///
    /// [参数] method：方法名；params：参数对象；limit：等待上限。
    /// [返回] IdeResult<Value>：服务器返回的结果；超时或服务器报错时返回错误。
    /// 最近修改时间：2026-12-18 03:06:40 新增可指定超时的语言服务器请求。
    async fn request_with_timeout(&self, method: &str, params: Value, limit: Duration) -> IdeResult<Value> {
        // 1. 先登记等待方，再写请求，避免响应比登记更快。
        let id = self.pending.allocate();
        let (sender, receiver) = oneshot::channel();
        self.pending.insert(id, sender);
        let body = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        }))
        .map_err(|error| IdeError::internal(format!("序列化请求 {method} 失败: {error}")))?;

        if let Err(error) = self.write(&body).await {
            self.pending.discard(id);
            return Err(error);
        }

        // 2. 等配对的响应；超时后清掉等待方并按失败处理。
        match timeout(limit, receiver).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err(error))) => {
                Err(IdeError::new(ErrorKind::Protocol, format!("语言服务器对 {method} 返回错误: {error}")))
            }
            Ok(Err(_)) => Err(IdeError::new(ErrorKind::Protocol, "语言服务器连接已关闭")),
            Err(_) => {
                self.pending.discard(id);
                Err(IdeError::new(ErrorKind::TimedOut, format!("语言服务器请求 {method} 超时")))
            }
        }
    }

    /// 发出一个通知：不等待响应。
    ///
    /// [参数] method：方法名；params：参数对象。
    /// [返回] IdeResult<()>：写成功返回 Ok。
    /// 最近修改时间：2026-12-18 03:06:40 新增语言服务器通知。
    pub async fn notify(&self, method: &str, params: Value) -> IdeResult<()> {
        let body = serde_json::to_string(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .map_err(|error| IdeError::internal(format!("序列化通知 {method} 失败: {error}")))?;
        self.write(&body).await
    }

    /// 写一帧到服务器标准输入。
    ///
    /// [参数] body：已序列化的 JSON 文本。
    /// [返回] IdeResult<()>：写成功返回 Ok。
    /// 最近修改时间：2026-12-18 03:06:40 新增语言服务器帧写入。
    async fn write(&self, body: &str) -> IdeResult<()> {
        let mut stdin = self.stdin.lock().await;
        write_message(&mut *stdin, body).await
    }

    /// 询问某个位置的定义。
    ///
    /// [参数] uri：文档的统一资源标识；position：零基行号与 UTF-16 列号。
    /// [返回] IdeResult<Vec<Location>>：定义位置列表；没有定义时返回空列表。
    /// 最近修改时间：2026-12-18 03:06:40 新增定义请求与位置映射。
    pub async fn definition(&self, uri: &str, position: Pos) -> IdeResult<Vec<Location>> {
        let params = json!({
            "textDocument": {"uri": uri},
            "position": {"line": position.line, "character": position.col}
        });
        let result = self.request("textDocument/definition", params).await?;
        Ok(parse_locations(&result))
    }

    /// 告诉服务器某个文档已打开。
    ///
    /// [参数] uri：文档的统一资源标识；language_id：语言标识；text：文档全文；version：版本号。
    /// [返回] IdeResult<()>：写成功返回 Ok。
    /// 最近修改时间：2026-12-18 03:06:40 新增文档打开同步。
    pub async fn did_open(&self, uri: &str, language_id: &str, text: &str, version: i64) -> IdeResult<()> {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {"uri": uri, "languageId": language_id, "version": version, "text": text}
            }),
        )
        .await
    }

    /// 告诉服务器某个文档已变更：整篇替换。
    ///
    /// [参数] uri：文档的统一资源标识；version：版本号；text：变更后的全文。
    /// [返回] IdeResult<()>：写成功返回 Ok。
    /// 最近修改时间：2026-12-18 03:06:40 新增文档变更同步。
    pub async fn did_change(&self, uri: &str, version: i64, text: &str) -> IdeResult<()> {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": {"uri": uri, "version": version},
                "contentChanges": [{"text": text}]
            }),
        )
        .await
    }

    /// 关闭连接：先按协议关停，再终止进程树。
    ///
    /// [返回] 无；关停失败也一定终止子进程，避免残留。
    /// 最近修改时间：2026-12-18 03:06:40 新增语言服务器关闭与进程终止。
    pub async fn shutdown(&self) {
        // 1. 按协议关停：先请求 shutdown，再发 exit 通知。
        let _ = self.request_with_timeout("shutdown", Value::Null, SHUTDOWN_GRACE).await;
        let _ = self.notify("exit", Value::Null).await;

        // 2. 无论服务器是否自行退出，都终止进程树并回收子进程。
        let mut guard = self.child.lock().await;
        if let Some(mut child) = guard.take() {
            if let Some(pid) = child.id() {
                process::kill_tree_of(pid);
            }
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }

    /// 初始化握手返回的服务器信息。
    ///
    /// [返回] &Value：服务器信息对象，含名字与版本。
    /// 最近修改时间：2026-12-18 03:06:40 新增服务器信息读取。
    pub fn server_info(&self) -> &Value {
        &self.server_info
    }

    /// 服务器名字，握手结果里没有就返回空。
    ///
    /// [返回] Option<&str>：服务器名字。
    /// 最近修改时间：2026-12-18 03:06:40 新增服务器名字读取。
    pub fn server_name(&self) -> Option<&str> {
        self.server_info.get("serverInfo").and_then(|info| info.get("name")).and_then(Value::as_str)
    }

    /// 子进程标识。
    ///
    /// [返回] Option<u32>：子进程标识。
    /// 最近修改时间：2026-12-18 03:06:40 新增子进程标识读取。
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// 询问某个位置的使用处。
    ///
    /// [参数] uri：文档的统一资源标识；position：零基行号与 UTF-16 列号；
    /// include_declaration：是否把声明自身也算作使用处。
    /// [返回] IdeResult<Vec<Location>>：使用处位置列表；没有使用处时返回空列表。
    /// 最近修改时间：2026-12-25 23:50:00 新增使用处请求。
    pub async fn references(&self, uri: &str, position: Pos, include_declaration: bool) -> IdeResult<Vec<Location>> {
        let params = references_params(uri, position, include_declaration);
        let result = self.request("textDocument/references", params).await?;
        Ok(parse_locations(&result))
    }

    /// 询问某个位置在同一文档里的高亮。
    ///
    /// [参数] uri：文档的统一资源标识；position：零基行号与 UTF-16 列号。
    /// [返回] IdeResult<Vec<Highlight>>：文档内出现处列表；没有高亮时返回空列表。
    /// 最近修改时间：2026-12-26 10:00:00 新增文档内高亮请求。
    pub async fn document_highlights(&self, uri: &str, position: Pos) -> IdeResult<Vec<Highlight>> {
        let params = document_highlights_params(uri, position);
        let result = self.request("textDocument/documentHighlight", params).await?;
        Ok(parse_highlights(&result))
    }
}

impl Drop for LanguageServerClient {
    /// 连接被丢弃时终止进程树，避免语言服务器留在后台。
    fn drop(&mut self) {
        if let Some(pid) = self.pid {
            process::kill_tree_of(pid);
        }
    }
}

/// 读循环：读帧、分类、应答服务器主动请求、把响应交给等待方。
///
/// [参数] stdout：子进程标准输出；stdin：写通道，用于应答服务器主动请求；pending：等待表。
/// [返回] 无；任务在标准输出结束或读出错时退出。
/// 最近修改时间：2026-12-18 03:06:40 新增语言服务器读循环。
fn spawn_reader(stdout: tokio::process::ChildStdout, stdin: Arc<AsyncMutex<ChildStdin>>, pending: Arc<Pending>) {
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);
        loop {
            // 1. 读一帧；标准输出结束说明服务器退出了。
            let text = match read_message(&mut reader).await {
                Ok(text) => text,
                Err(error) => {
                    tracing::debug!(%error, "语言服务器输出读取结束");
                    break;
                }
            };
            let message: Value = match serde_json::from_str(&text) {
                Ok(message) => message,
                Err(error) => {
                    tracing::warn!(%error, "语言服务器消息不是合法 JSON");
                    continue;
                }
            };

            // 2. 按「有没有方法名」区分服务器主动请求、通知与响应。
            let method = message.get("method").and_then(Value::as_str);
            let id = message.get("id").cloned();
            match (method, id) {
                (Some(method), Some(id)) => {
                    answer_server_request(&stdin, method, id).await;
                }
                (Some(_), None) => {
                    tracing::trace!(method = ?method, "跳过语言服务器通知");
                }
                (None, Some(id)) => {
                    let Some(id) = id.as_i64() else { continue };
                    let Some(sender) = pending.take(id) else { continue };
                    let outcome = match message.get("error") {
                        Some(error) => Err(error.clone()),
                        None => Ok(message.get("result").cloned().unwrap_or(Value::Null)),
                    };
                    let _ = sender.send(outcome);
                }
                (None, None) => {}
            }
        }
    });
}

/// 应答服务器主动请求：登记能力类请求回空结果，其余按空结果应答后继续。
///
/// [参数] stdin：写通道；method：方法名；id：请求标识。
/// [返回] 无；写失败只记日志，不打断读循环。
/// 最近修改时间：2026-12-18 03:06:40 新增服务器主动请求应答。
async fn answer_server_request(stdin: &Arc<AsyncMutex<ChildStdin>>, method: &str, id: Value) {
    // 1. 工作区配置类请求要回数组，其余回空结果。
    let result = match method {
        "workspace/configuration" => json!([null]),
        _ => Value::Null,
    };
    let body = match serde_json::to_string(&json!({"jsonrpc": "2.0", "id": id, "result": result})) {
        Ok(body) => body,
        Err(error) => {
            tracing::warn!(%error, method, "序列化应答失败");
            return;
        }
    };
    let mut guard = stdin.lock().await;
    if let Err(error) = write_message(&mut *guard, &body).await {
        tracing::debug!(%error, method, "应答语言服务器请求失败");
    }
}

/// 排空标准错误：服务器的诊断信息进日志，不占住管道。
///
/// [参数] stderr：子进程标准错误。
/// [返回] 无；任务在标准错误结束时退出。
/// 最近修改时间：2026-12-18 03:06:40 新增语言服务器标准错误排空。
fn spawn_stderr_reader(stderr: tokio::process::ChildStderr) {
    tokio::spawn(async move {
        let mut reader = BufReader::new(stderr);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line).await {
                Ok(0) => break,
                Ok(_) => tracing::debug!(target: "lsp", "{}", line.trim_end()),
                Err(error) => {
                    tracing::debug!(%error, "语言服务器标准错误读取结束");
                    break;
                }
            }
        }
    });
}

/// 构造使用处请求的参数。
///
/// [参数] uri：文档的统一资源标识；position：零基行号与 UTF-16 列号；
/// include_declaration：是否包含声明自身。
/// [返回] Value：`textDocument/references` 请求参数。
/// 最近修改时间：2026-12-25 23:50:00 新增使用处请求参数构造。
fn references_params(uri: &str, position: Pos, include_declaration: bool) -> Value {
    json!({
        "textDocument": {"uri": uri},
        "position": {"line": position.line, "character": position.col},
        "context": {"includeDeclaration": include_declaration}
    })
}

/// 构造文档内高亮请求的参数。
///
/// [参数] uri：文档的统一资源标识；position：零基行号与 UTF-16 列号。
/// [返回] Value：`textDocument/documentHighlight` 请求参数。
/// 最近修改时间：2026-12-26 10:00:00 新增文档内高亮请求参数构造。
fn document_highlights_params(uri: &str, position: Pos) -> Value {
    json!({
        "textDocument": {"uri": uri},
        "position": {"line": position.line, "character": position.col}
    })
}

/// 把文档内高亮请求的结果解析成高亮列表。
///
/// [参数] result：服务器返回的结果对象，可为空或高亮数组。
/// [返回] Vec<Highlight>：解析出的高亮；格式不认识或缺区间的条目被跳过。
/// 最近修改时间：2026-12-26 10:00:00 新增文档内高亮结果解析。
fn parse_highlights(result: &Value) -> Vec<Highlight> {
    let Value::Array(items) = result else { return Vec::new() };
    items
        .iter()
        .filter_map(|item| {
            let range = parse_range(item.get("range")?);
            let kind = match item.get("kind").and_then(Value::as_u64) {
                Some(2) => HighlightKind::Read,
                Some(3) => HighlightKind::Write,
                _ => HighlightKind::Text,
            };
            Some(Highlight { range, kind })
        })
        .collect()
}

/// 把定义请求的结果解析成位置列表。
///
/// [参数] result：服务器返回的结果对象，可为空、单个位置或位置数组。
/// [返回] Vec<Location>：位置列表；没有定义时为空列表。
/// 最近修改时间：2026-12-18 03:06:40 新增定义结果解析。
fn parse_locations(result: &Value) -> Vec<Location> {
    match result {
        Value::Null => Vec::new(),
        Value::Array(items) => items.iter().filter_map(parse_location).collect(),
        value => parse_location(value).into_iter().collect(),
    }
}

/// 把一个位置对象解析成位置；格式不认识就跳过。
///
/// [参数] value：服务器返回的单个位置对象。
/// [返回] Option<Location>：能解析时返回位置，否则返回空。
/// 最近修改时间：2026-12-18 03:06:40 新增单个定义位置解析。
fn parse_location(value: &Value) -> Option<Location> {
    let uri = value.get("uri").or_else(|| value.get("targetUri"))?.as_str()?;
    let range = value.get("range").or_else(|| value.get("targetRange"));
    let range = match range {
        Some(range) => parse_range(range),
        None => Range::default(),
    };
    Some(match uri_to_path(uri) {
        Some(path) => Location::file(path, range),
        None => Location { path: PathBuf::from(uri).into(), range, uri: Some(uri.to_string()) },
    })
}

/// 解析语言服务器返回的区间：零基行号与 UTF-16 列号，与 IPC 坐标一致。
///
/// [参数] value：区间对象。
/// [返回] Range：解析出的区间。
/// 最近修改时间：2026-12-18 03:06:40 新增定义区间解析。
fn parse_range(value: &Value) -> Range {
    Range { start: parse_pos(value.get("start")), end: parse_pos(value.get("end")) }
}

/// 解析语言服务器返回的位置。
///
/// [参数] value：位置对象，可为空。
/// [返回] Pos：解析出的位置。
/// 最近修改时间：2026-12-18 03:06:40 新增定义位置解析。
fn parse_pos(value: Option<&Value>) -> Pos {
    Pos {
        line: value.and_then(|value| value.get("line")).and_then(Value::as_u64).unwrap_or_default() as u32,
        col: value.and_then(|value| value.get("character")).and_then(Value::as_u64).unwrap_or_default() as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 空结果解析成空列表。
    #[test]
    fn parses_a_null_result_as_no_location() {
        assert!(parse_locations(&Value::Null).is_empty());
    }

    /// 单个位置对象解析成位置列表。
    #[test]
    fn parses_a_single_location() {
        let result = json!({
            "uri": "file:///F:/binance-wangge-go/spotgrid/init.go",
            "range": {"start": {"line": 25, "character": 5}, "end": {"line": 25, "character": 13}}
        });
        let locations = parse_locations(&result);
        assert_eq!(locations.len(), 1);
        assert_eq!(locations[0].range.start, Pos::new(25, 5));
        assert_eq!(locations[0].range.end, Pos::new(25, 13));
    }

    /// 使用处请求带上声明开关，并把坐标映射成服务器要求的字段名。
    #[test]
    fn builds_references_params_with_declaration_flag() {
        let excluded = references_params("file:///a.go", Pos::new(3, 7), false);
        assert_eq!(excluded["textDocument"]["uri"], "file:///a.go");
        assert_eq!(excluded["position"]["line"], 3);
        assert_eq!(excluded["position"]["character"], 7);
        assert_eq!(excluded["context"]["includeDeclaration"], false);

        let included = references_params("file:///a.go", Pos::new(3, 7), true);
        assert_eq!(included["context"]["includeDeclaration"], true);
    }

    /// 文档内高亮请求把坐标映射成服务器要求的字段名，并省略上下文。
    #[test]
    fn builds_document_highlights_params() {
        let params = document_highlights_params("file:///a.go", Pos::new(3, 7));
        assert_eq!(params["textDocument"]["uri"], "file:///a.go");
        assert_eq!(params["position"]["line"], 3);
        assert_eq!(params["position"]["character"], 7);
        assert!(params.get("context").is_none());
    }

    /// 文档内高亮结果按读写类别映射，未知类别归为普通文本，空结果得到空列表。
    #[test]
    fn parses_document_highlights_kinds() {
        let result = json!([
            {"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}}, "kind": 1},
            {"range": {"start": {"line": 2, "character": 2}, "end": {"line": 2, "character": 5}}, "kind": 2},
            {"range": {"start": {"line": 3, "character": 2}, "end": {"line": 3, "character": 5}}, "kind": 3},
            {"range": {"start": {"line": 4, "character": 2}, "end": {"line": 4, "character": 5}}}
        ]);
        let highlights = parse_highlights(&result);
        assert_eq!(highlights.len(), 4);
        assert_eq!(highlights[0].kind, HighlightKind::Text);
        assert_eq!(highlights[1].kind, HighlightKind::Read);
        assert_eq!(highlights[2].kind, HighlightKind::Write);
        assert_eq!(highlights[3].kind, HighlightKind::Text);
        assert_eq!(highlights[1].range.start, Pos::new(2, 2));
        assert_eq!(highlights[1].range.end, Pos::new(2, 5));
        assert!(parse_highlights(&Value::Null).is_empty());
    }

    /// 非 file 协议的目标保留统一资源标识，交界面按虚拟文档打开。
    #[test]
    fn keeps_non_file_targets_as_virtual_locations() {
        let result = json!({
            "uri": "jdt://contents/Foo.class",
            "range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 3}}
        });
        let locations = parse_locations(&result);
        assert_eq!(locations.len(), 1);
        assert_eq!(locations[0].uri.as_deref(), Some("jdt://contents/Foo.class"));
    }
}
