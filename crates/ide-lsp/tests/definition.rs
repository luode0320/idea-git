//! 真实语言服务器的定义请求测试。
//!
//! 用例启动真实的 Go 语言服务器，对样本工程发起定义请求，断言返回的位置非空且
//! 指向另一个文件里的定义行。测试结束必须确认语言服务器子进程已退出。

use ide_core::process::process_alive;
use ide_core::tool_path::{find_command, search_path_in};
use ide_lsp::client::LanguageServerClient;
use ide_lsp::uri::path_to_uri;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 仓库内的 Go 夹具：跨文件调用在 cmd/server/main.go，定义在 internal/store/store.go。
const FIXTURE_ROOT: &str = "../../fixtures/go-app";
/// 夹具里的调用点：零基第 13 行第 14 列是 New 标识符的起点。
const FIXTURE_CALL: (u32, u32) = (13, 14);
/// 夹具里的定义：零基第 32 行是 New 的定义行。
const FIXTURE_DEFINITION_LINE: u32 = 32;
/// 夹具里定义所在文件。
const FIXTURE_DEFINITION_FILE: &str = "internal/store/store.go";

/// 只读样本工程：调用点在入口文件零基第 44 行第 26 列，定义在 spotgrid/init.go。
const SAMPLE_ROOT: &str = "F:/binance-wangge-go";
const SAMPLE_CALL: (u32, u32) = (44, 26);
const SAMPLE_DEFINITION_FILE: &str = "spotgrid/init.go";

/// 启动语言服务器：先找可执行文件，再完成初始化握手。
///
/// [参数] root：工作区根目录。
/// [返回] (LanguageServerClient, PathBuf)：已初始化的客户端与可执行文件路径。
/// 最近修改时间：2026-12-18 03:20:15 新增测试用语言服务器启动。
async fn start_server(root: &Path) -> (LanguageServerClient, PathBuf) {
    let search = search_path_in(root);
    let executable = find_command("gopls", &search, root).expect("找不到 gopls：先安装 Go 语言服务器再跑本用例");
    let client = LanguageServerClient::start(&executable, &[], root, None).await.expect("语言服务器初始化失败");
    (client, executable)
}

/// 打开文档：把文件全文发给服务器，否则它没有该文件的内容。
///
/// [参数] client：已初始化的客户端；path：文档路径。
/// [返回] 无。
/// 最近修改时间：2026-12-18 03:20:15 新增测试用文档打开。
async fn open_document(client: &LanguageServerClient, path: &Path) {
    let text = std::fs::read_to_string(path).expect("读取样本文件失败");
    client.did_open(&path_to_uri(path), "go", &text, 1).await.expect("发送文档打开失败");
}

/// 仓库内夹具的跨文件定义跳转。
///
/// [返回] 无；断言失败即停止。
/// 最近修改时间：2026-12-18 03:20:15 新增夹具跨文件定义跳转用例。
#[tokio::test(flavor = "multi_thread")]
async fn resolves_a_definition_in_the_repository_fixture() {
    let root = Path::new(FIXTURE_ROOT).canonicalize().expect("夹具目录不存在");
    let (client, executable) = start_server(&root).await;
    let pid = client.pid();

    let entry = root.join("cmd/server/main.go");
    open_document(&client, &entry).await;
    // 语言服务器收到文档后才会解析它，首次解析需要一点时间。
    tokio::time::sleep(Duration::from_millis(800)).await;

    let uri = path_to_uri(&entry);
    let locations =
        client.definition(&uri, ide_core::Pos::new(FIXTURE_CALL.0, FIXTURE_CALL.1)).await.expect("定义请求失败");
    assert!(!locations.is_empty(), "定义位置列表不能为空");

    let target = &locations[0];
    let target_path = target.path.to_string_lossy().replace('\\', "/");
    assert!(
        target_path.ends_with(FIXTURE_DEFINITION_FILE),
        "定义目标应为 {FIXTURE_DEFINITION_FILE}，实际 {target_path}"
    );
    assert_eq!(
        target.range.start.line, FIXTURE_DEFINITION_LINE,
        "定义行应为第 {FIXTURE_DEFINITION_LINE} 行，实际 {}",
        target.range.start.line
    );
    println!("夹具定义位置: {target_path} 第 {} 行", target.range.start.line);

    client.shutdown().await;
    assert!(!process_alive(pid.expect("语言服务器应有进程标识")), "语言服务器子进程必须退出");
    println!("语言服务器 {} 已退出", executable.display());
}

/// 只读样本工程的跨文件定义跳转。
///
/// [返回] 无；样本工程不存在时跳过该用例，其余用例不受影响。
/// 最近修改时间：2026-12-18 03:20:15 新增样本工程定义跳转用例。
#[tokio::test(flavor = "multi_thread")]
async fn resolves_a_definition_in_the_read_only_sample() {
    let root = Path::new(SAMPLE_ROOT);
    if !root.is_dir() {
        println!("只读样本工程 {SAMPLE_ROOT} 不存在，跳过该用例");
        return;
    }
    let root = root.canonicalize().expect("样本工程目录不可读");
    let (client, executable) = start_server(&root).await;
    let pid = client.pid();

    let entry = root.join("main.go");
    open_document(&client, &entry).await;
    tokio::time::sleep(Duration::from_millis(800)).await;

    let uri = path_to_uri(&entry);
    let locations =
        client.definition(&uri, ide_core::Pos::new(SAMPLE_CALL.0, SAMPLE_CALL.1)).await.expect("定义请求失败");
    assert!(!locations.is_empty(), "定义位置列表不能为空");

    let target = &locations[0];
    let target_path = target.path.to_string_lossy().replace('\\', "/");
    assert!(
        target_path.contains("spotgrid") && target_path.ends_with(SAMPLE_DEFINITION_FILE),
        "定义目标应指向 {SAMPLE_DEFINITION_FILE}，实际 {target_path}"
    );
    println!("样本定义位置: {target_path} 第 {} 行", target.range.start.line);

    client.shutdown().await;
    assert!(!process_alive(pid.expect("语言服务器应有进程标识")), "语言服务器子进程必须退出");
    println!("语言服务器 {} 已退出", executable.display());
}
