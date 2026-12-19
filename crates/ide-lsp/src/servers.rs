//! 语言服务器配置结构与候选服务器的挑选规则。
//!
//! 配置来自各语言定义文件的 `[[language-servers]]` 段：一个语言可声明多个服务器，
//! 第一个是首选，其余标为备选。挑选规则只依赖配置本身与根标记命中数；根标记
//! 怎么命中由调用方判定，宿主用语言定义文件同一套标记语义。

use serde::{Deserialize, Serialize};

/// 一个语言服务器的配置，字段与语言定义文件的 `[[language-servers]]` 段一一对应。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct LanguageServerConfig {
    /// 服务器名字，如 `gopls`。
    pub name: String,
    /// 可执行文件名或路径。
    pub command: String,
    /// 启动参数。
    #[serde(default)]
    pub args: Vec<String>,
    /// 备选服务器：首选服务器不可用时才用这个。
    #[serde(default)]
    pub fallback: bool,
    /// 根标记：工作区里存在这些文件之一时该服务器才属于这个工作区。
    #[serde(default)]
    pub root_markers: Vec<String>,
    /// 根标记必须命中，否则该服务器不在这个工作区里启用。
    #[serde(default)]
    pub require_root_marker: bool,
    /// 下发给服务器的初始化选项。
    #[serde(default)]
    pub initialization_options: Option<serde_json::Value>,
    /// 服务器 `workspace/configuration` 请求的应答内容。
    #[serde(default)]
    pub settings: Option<serde_json::Value>,
    /// 安装提示，供设置界面展示。
    #[serde(default)]
    pub install_hint: Option<String>,
    /// 该服务器服务的语言标识；缺省时用语言自身的标识。
    #[serde(default)]
    pub language_id: Option<String>,
    /// 该服务器承担的能力（`completion`、`diagnostics` 等）；空表示全部。
    #[serde(default)]
    pub features: Vec<String>,
    /// 保留的代码动作种类，按语言服务器协议的 `only` 匹配；空表示全部保留。
    #[serde(default)]
    pub code_action_kinds: Vec<String>,
    /// 该服务器取代的其它服务器名：它服务文件时那些服务器不再使用。
    #[serde(default)]
    pub replaces: Vec<String>,
    /// 该服务器一并服务的其它语言。
    #[serde(default)]
    pub joins: Option<String>,
    /// 该服务器读取的文件范围；空表示该语言的全部文件。
    #[serde(default)]
    pub files: Vec<String>,
    /// 以 TCP 方式连接的服务器地址。
    #[serde(default)]
    pub connect: Option<String>,
    /// 服务器启动所必需的环境变量。
    #[serde(default)]
    pub requires_env: Vec<String>,
    /// 服务器可用的最新 Java 版本。
    #[serde(default)]
    pub max_java: Option<u32>,
    /// 服务器是否注册其它语言文档。
    #[serde(default)]
    pub dynamic_documents: bool,
    /// 应答 `workspace/configuration` 后是否重新同步已打开的文档。
    #[serde(default)]
    pub resync_on_configuration: bool,
    /// 忽略的进度令牌前缀。
    #[serde(default)]
    pub ignored_progress_token_prefixes: Vec<String>,
    /// 无项目配置文件时把源文件注册进 tsserver 项目。
    #[serde(default)]
    pub tsserver_project: bool,
}

/// 按根标记命中数与首选、备选关系挑选候选服务器。
///
/// 命中根标记更多的服务器在前；命中数相同时首选服务器先于备选服务器，
/// 两者都相同的保持语言定义文件里的次序。要求根标记却没有命中的服务器被排除。
///
/// [参数] servers：某个语言声明的全部服务器配置；hits：判定某个服务器命中了多少个根标记。
/// [返回] Vec<&LanguageServerConfig>：排好序的候选服务器。
/// 最近修改时间：2026-12-18 03:14:20 新增语言服务器候选挑选规则。
pub fn select_servers(
    servers: &[LanguageServerConfig],
    hits: impl Fn(&LanguageServerConfig) -> usize,
) -> Vec<&LanguageServerConfig> {
    let mut candidates: Vec<(&LanguageServerConfig, usize)> =
        servers.iter().map(|server| (server, hits(server))).collect();
    candidates.retain(|(server, count)| !server.require_root_marker || *count > 0);
    candidates.sort_by(|(left_server, left_count), (right_server, right_count)| {
        right_count.cmp(left_count).then_with(|| left_server.fallback.cmp(&right_server.fallback))
    });
    candidates.into_iter().map(|(server, _)| server).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 构造一个只有名字与命令的服务器配置。
    ///
    /// [参数] name：服务器名字。
    /// [返回] LanguageServerConfig：服务器配置。
    /// 最近修改时间：2026-12-18 03:14:20 新增测试用服务器配置。
    fn server(name: &str) -> LanguageServerConfig {
        LanguageServerConfig {
            name: name.to_string(),
            command: name.to_string(),
            args: Vec::new(),
            fallback: false,
            root_markers: Vec::new(),
            require_root_marker: false,
            initialization_options: None,
            settings: None,
            install_hint: None,
            language_id: None,
            features: Vec::new(),
            code_action_kinds: Vec::new(),
            replaces: Vec::new(),
            joins: None,
            files: Vec::new(),
            connect: None,
            requires_env: Vec::new(),
            max_java: None,
            dynamic_documents: false,
            resync_on_configuration: false,
            ignored_progress_token_prefixes: Vec::new(),
            tsserver_project: false,
        }
    }

    /// 首选服务器排在备选服务器之前。
    #[test]
    fn preferred_servers_come_first() {
        let mut fallback = server("pyright");
        fallback.fallback = true;
        let servers = vec![fallback, server("gopls")];
        let picked = select_servers(&servers, |_| 0);
        let names: Vec<&str> = picked.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, vec!["gopls", "pyright"]);
    }

    /// 要求根标记却没有命中的服务器被排除。
    #[test]
    fn drops_servers_whose_required_root_marker_is_missing() {
        let mut needed = server("ruff");
        needed.require_root_marker = true;
        needed.root_markers = vec!["ruff.toml".to_string()];
        let servers = vec![needed, server("gopls")];
        let picked = select_servers(&servers, |_| 0);
        let names: Vec<&str> = picked.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, vec!["gopls"]);
    }

    /// 命中根标记更多的服务器排在前面。
    #[test]
    fn servers_with_more_marker_hits_come_first() {
        let mut needed = server("biome");
        needed.require_root_marker = true;
        needed.root_markers = vec!["biome.json".to_string()];
        let servers = vec![server("vtsls"), needed];
        let picked = select_servers(&servers, |server| usize::from(server.name == "biome"));
        let names: Vec<&str> = picked.iter().map(|server| server.name.as_str()).collect();
        assert_eq!(names, vec!["biome", "vtsls"]);
    }
}
