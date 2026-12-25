//! 语言服务器命令域：按语言挑选语言服务器，把定义、使用处与文档高亮请求转给它。
//!
//! 本域服务跳转到定义、查找使用处与文档内高亮：命令返回位置或高亮列表。语言服务器的进程与
//! 协议细节由 [`ide_lsp::client`] 承担，本文件只做「挑服务器、保证文档已同步、发起请求」。

use crate::Host;
use crate::project::Project;
use ide_command::command;
use ide_core::{IdeError, IdeResult, LanguageId, Location, Pos};
use ide_lsp::client::LanguageServerClient;
use ide_lsp::servers::LanguageServerConfig;
use ide_lsp::types::Highlight;
use ide_lsp::uri::path_to_uri;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

/// 语言服务器托管对象：按服务器名缓存已连接的客户端，随项目一起存活。
///
/// 项目关闭时它被丢弃，客户端随之丢弃，客户端的 `Drop` 会终止语言服务器的
/// 进程树，服务器不会留在后台。
pub struct LanguageServers {
    /// 工作区根目录：语言服务器以它为工作区启动。
    root: PathBuf,
    /// 语言标识到候选服务器配置的映射，来自语言定义文件。
    languages: HashMap<LanguageId, Vec<LanguageServerConfig>>,
    /// 已连接的客户端，按服务器名缓存：同一台服务器只启动一次。
    clients: Mutex<HashMap<String, Arc<LanguageServerClient>>>,
    /// 已同步给服务器的文档：统一资源标识到版本号。
    open: Mutex<HashMap<String, i64>>,
    /// 没有可用语言服务器时为真：LightEdit 与未受信项目。
    disabled: bool,
}

/// 一台已连接的语言服务器：它服务的语言、配置与连接。
struct ServerConnection {
    /// 该服务器声明的语言标识：缺省时用文件自身的语言。
    language: String,
    /// 与它建立的连接。
    client: Arc<LanguageServerClient>,
}

impl LanguageServers {
    /// 一个工作区根目录上的语言服务器托管对象。
    ///
    /// [参数] root：工作区根目录；languages：语言标识到候选服务器配置的映射。
    /// [返回] Self：尚未连接任何服务器的托管对象。
    /// 最近修改时间：2026-12-18 14:20:00 新增语言服务器托管对象。
    pub fn new(root: PathBuf, languages: HashMap<LanguageId, Vec<LanguageServerConfig>>) -> Self {
        Self { root, languages, clients: Mutex::new(HashMap::new()), open: Mutex::new(HashMap::new()), disabled: false }
    }

    /// 一个不提供任何语言服务器的托管对象：LightEdit 与未受信项目用它。
    ///
    /// [参数] root：工作区根目录。
    /// [返回] Self：所有查询都返回「没有服务器」的对象。
    /// 最近修改时间：2026-12-18 14:20:00 新增无语言服务器的托管对象。
    pub fn disabled(root: PathBuf) -> Self {
        Self {
            root,
            languages: HashMap::new(),
            clients: Mutex::new(HashMap::new()),
            open: Mutex::new(HashMap::new()),
            disabled: true,
        }
    }

    /// 为某个文件挑一台语言服务器，连不上就换一个候选。
    ///
    /// [参数] language：文件所属的语言；path：请求定义的文件路径。
    /// [返回] IdeResult<ServerConnection>：连上的服务器；没有可用服务器时返回错误。
    /// 最近修改时间：2026-12-18 14:20:00 新增按文件挑选语言服务器。
    async fn server_for(&self, language: &LanguageId) -> IdeResult<ServerConnection> {
        if self.disabled {
            return Err(IdeError::unavailable("该窗口没有可用的语言服务器"));
        }
        let candidates = self.languages.get(language).map(Vec::as_slice).unwrap_or(&[]);
        if candidates.is_empty() {
            return Err(IdeError::unavailable(format!("{language} 没有配置语言服务器")));
        }

        // 1. 已连上的服务器先复用：同一台服务器不重复启动。
        let mut clients = self.clients.lock().await;
        for config in candidates {
            if let Some(client) = clients.get(&config.name).cloned() {
                return Ok(ServerConnection { language: server_language(config, language), client });
            }
        }

        // 2. 逐个候选尝试：首选连不上就退到下一个。
        let mut last_error = None;
        for config in candidates {
            match self.start_server(config).await {
                Ok(client) => {
                    let client = Arc::new(client);
                    clients.insert(config.name.clone(), client.clone());
                    return Ok(ServerConnection { language: server_language(config, language), client });
                }
                Err(error) => {
                    tracing::warn!(server = %config.name, %error, "语言服务器启动失败");
                    last_error = Some(error);
                }
            }
        }
        Err(last_error.unwrap_or_else(|| IdeError::unavailable("没有可用的语言服务器")))
    }

    /// 启动一台语言服务器并完成初始化握手。
    ///
    /// [参数] config：服务器配置。
    /// [返回] IdeResult<LanguageServerClient>：握手成功的连接。
    /// 最近修改时间：2026-12-18 14:20:00 新增语言服务器启动。
    async fn start_server(&self, config: &LanguageServerConfig) -> IdeResult<LanguageServerClient> {
        let search = ide_core::tool_path::search_path_in(&self.root);
        let executable = ide_core::tool_path::find_command(&config.command, &search, &self.root)
            .ok_or_else(|| IdeError::unavailable(format!("找不到语言服务器可执行文件 {}", config.command)))?;
        LanguageServerClient::start(&executable, &config.args, &self.root, config.initialization_options.clone()).await
    }

    /// 保证服务器已经拿到这个文件的最新内容。
    ///
    /// [参数] connection：连上的服务器；path：文件路径；text：文件当前内容；
    /// language：文件语言标识；version：文档版本号。
    /// [返回] IdeResult<()>：同步完成返回 Ok。
    /// 最近修改时间：2026-12-18 14:20:00 新增文档同步保证。
    async fn ensure_document(
        &self,
        connection: &ServerConnection,
        path: &Path,
        text: &str,
        language: &str,
        version: i64,
    ) -> IdeResult<()> {
        let uri = path_to_uri(path);
        let mut open = self.open.lock().await;
        match open.get(&uri) {
            Some(synced) if *synced == version => return Ok(()),
            Some(_) => {
                connection.client.did_change(&uri, version, text).await?;
            }
            None => {
                connection.client.did_open(&uri, language, text, version).await?;
            }
        }
        open.insert(uri, version);
        Ok(())
    }
}

/// 服务器声明的语言标识：语言定义文件里的 `language-id` 优先，
/// 缺省时用文件自身的语言。
///
/// [参数] config：服务器配置；language：文件自身的语言标识。
/// [返回] String：同步文档时用的语言标识。
/// 最近修改时间：2026-12-18 14:20:00 新增服务器语言标识判定。
fn server_language(config: &LanguageServerConfig, language: &LanguageId) -> String {
    config.language_id.clone().unwrap_or_else(|| language.as_str().to_string())
}

/// 为请求挑选语言服务器并保证文档已同步，返回客户端与文档的统一资源标识。
///
/// [参数] project：当前项目；path：发起请求的文件路径。
/// [返回] IdeResult<(Arc<LanguageServerClient>, String)>：连上的客户端与文件 URI。
/// 最近修改时间：2026-12-25 23:50:00 新增定义与使用处共用的连接和文档同步。
async fn server_and_document(project: &Project, path: &Path) -> IdeResult<(Arc<LanguageServerClient>, String)> {
    let servers = project.language_servers.lock().await;
    let language = project.languages.detect(path, None);
    let connection = servers.server_for(&language).await?;

    // 文档没在编辑器里打开时，服务器拿不到它的内容，请求会落空：
    // 按磁盘内容同步过去。
    let (text, version) = match project.documents.by_path(path) {
        Some(doc) => {
            let snapshot = project.documents.text_snapshot(doc)?;
            (snapshot.text, i64::from(snapshot.version))
        }
        None => {
            let loaded = project.documents.load_file(path)?;
            (loaded.text, 1)
        }
    };
    servers.ensure_document(&connection, path, &text, &connection.language, version).await?;
    Ok((connection.client, path_to_uri(path)))
}

/// 跳转到定义：问语言服务器某处符号的定义在哪里，返回定义位置列表。
///
/// [参数] host：宿主；window：发起调用的窗口；path：发起请求的文件路径；
/// position：零基行号与 UTF-16 列号。
/// [返回] IdeResult<Vec<Location>>：定义位置列表；该处没有定义时返回空列表。
/// 最近修改时间：2026-12-25 23:50:00 复用连接与文档同步助手。
#[command(trust = trusted)]
pub async fn lsp_definition(host: &Host, window: &str, path: PathBuf, position: Pos) -> IdeResult<Vec<Location>> {
    let project = host.project(window)?;
    let (client, uri) = server_and_document(project.as_ref(), &path).await?;
    client.definition(&uri, position).await
}

/// 查找使用处：问语言服务器某处符号在哪些地方被引用，返回使用处位置列表。
///
/// [参数] host：宿主；window：发起调用的窗口；path：发起请求的文件路径；
/// position：零基行号与 UTF-16 列号；include_declaration：是否把声明自身也算作使用处。
/// [返回] IdeResult<Vec<Location>>：使用处位置列表；没有被引用时返回空列表。
/// 最近修改时间：2026-12-25 23:50:00 新增查找使用处命令。
#[command(trust = trusted)]
pub async fn lsp_references(
    host: &Host,
    window: &str,
    path: PathBuf,
    position: Pos,
    include_declaration: bool,
) -> IdeResult<Vec<Location>> {
    let project = host.project(window)?;
    let (client, uri) = server_and_document(project.as_ref(), &path).await?;
    client.references(&uri, position, include_declaration).await
}

/// 文档内高亮：问语言服务器某处符号在同一文档里的出现处，返回带读写类别的高亮列表。
///
/// [参数] host：宿主；window：发起调用的窗口；path：发起请求的文件路径；
/// position：零基行号与 UTF-16 列号。
/// [返回] IdeResult<Vec<Highlight>>：文档内高亮列表；没有出现处时返回空列表。
/// 最近修改时间：2026-12-26 10:00:00 新增文档内高亮命令。
#[command(trust = trusted)]
pub async fn lsp_document_highlights(
    host: &Host,
    window: &str,
    path: PathBuf,
    position: Pos,
) -> IdeResult<Vec<Highlight>> {
    let project = host.project(window)?;
    let (client, uri) = server_and_document(project.as_ref(), &path).await?;
    client.document_highlights(&uri, position).await
}

ide_command::domain!(lsp: lsp_definition, lsp_references, lsp_document_highlights);
