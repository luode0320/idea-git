//! 宿主语言服务器命令的接口级测试。
//!
//! 用例打开仓库内的 Go 夹具，对跨文件调用点发起定义请求、对函数声明处发起使用处请求，
//! 断言命令返回的位置；项目关闭后断言语言服务器子进程不再存活。

#[path = "common/mod.rs"]
mod common;

use ide_core::process::process_alive;
use ide_core::{Location, Pos};
use ide_host::Host;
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
/// 夹具里的声明点：零基第 32 行第 5 列是 New 标识符的起点。
const FIXTURE_DECLARATION: (u32, u32) = (32, 5);
/// 夹具里跨文件调用点所在文件与零基行号。
const FIXTURE_USAGE_FILE: &str = "cmd/server/main.go";
const FIXTURE_USAGE_LINE: u32 = 13;
/// 夹具测试文件里 New 使用处的零基行号。
const FIXTURE_TEST_USAGE_LINES: [u32; 4] = [9, 21, 32, 46];

/// 夹具里同文档有声明与读取的符号：Get 的参数 id（零基第 49 行第 20 列）。
const FIXTURE_HIGHLIGHT_POSITION: (u32, u32) = (49, 20);
/// 参数 id 在本文件里的读取位置（零基第 52 行）。
const FIXTURE_HIGHLIGHT_READ_LINE: u32 = 52;

/// 打开夹具工程：夹具只读，按原样打开即可。
///
/// 宿主的配置与数据目录放在临时目录里，不写进仓库的夹具目录。
///
/// [参数] base：宿主配置与数据目录的落点。
/// [返回] (Host, PathBuf)：宿主与夹具根目录。
/// 最近修改时间：2026-12-18 17:10:00 新增测试用夹具工程打开。
fn open_fixture(base: &Path) -> (Host, PathBuf) {
    let root = Path::new(FIXTURE_ROOT).canonicalize().expect("夹具目录不存在");
    let host = Host::new(common::host_config(base));
    host.trust.decide(&root, true, false).expect("信任夹具工程失败");
    host.open_project("main", &root).expect("打开夹具工程失败");
    (host, root)
}

/// 命令返回的定义位置：断言非空并指向预期的文件与行。
///
/// [参数] locations：命令返回的位置列表。
/// [返回] 无；断言失败即停止。
/// 最近修改时间：2026-12-18 14:35:00 新增定义位置断言。
fn assert_definition(locations: &[Location]) {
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
}

/// 当前测试进程的子进程标识：语言服务器是宿主在本进程内启动的子进程。
///
/// [返回] Vec<u32>：本进程直接与间接启动的子进程标识。
/// 最近修改时间：2026-12-18 17:05:00 新增子进程标识采集。
fn child_pids() -> Vec<u32> {
    ide_core::process::descendants(std::process::id())
}

/// 跳转到定义命令对夹具工程返回非空的位置列表。
///
/// [返回] 无；断言失败即停止。
/// 最近修改时间：2026-12-18 17:05:00 新增跳转定义命令用例。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_definition_command_returns_the_definition_location() {
    let scratch = tempfile::tempdir().expect("临时目录不可用");
    let (host, root) = open_fixture(scratch.path());
    let entry = root.join("cmd/server/main.go");

    let locations = ide_host::ops::lsp::lsp_definition(&host, "main", entry, Pos::new(FIXTURE_CALL.0, FIXTURE_CALL.1))
        .await
        .expect("跳转到定义命令失败");
    assert_definition(&locations);

    // 语言服务器是本进程启动的子进程：命令成功后它必须已经在跑。
    let started = child_pids();
    assert!(started.iter().any(|pid| process_alive(*pid)), "命令成功时语言服务器必须已启动: {started:?}");

    // 项目关闭后语言服务器的子进程必须退出。
    // 手上不能留着项目的引用：项目被丢弃时托管对象才随之丢弃，
    // 客户端的 `Drop` 才会终止语言服务器的进程树。
    host.close_project("main");
    for pid in started {
        // 关闭线程只负责终止子进程，僵尸进程要等运行时驱动轮询时异步回收；
        // 这里在有限时间内轮询等待，超时仍未退出才判定失败。
        let mut alive = process_alive(pid);
        for _ in 0..100 {
            if !alive {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
            alive = process_alive(pid);
        }
        assert!(!alive, "项目关闭后语言服务器子进程 {pid} 必须退出");
    }
}

/// 位置的路径是否落在夹具的某个文件上。
///
/// [参数] location：语言服务器返回的位置；file：夹具相对文件路径。
/// [返回] bool：路径末尾匹配夹具文件时为真。
/// 最近修改时间：2026-12-25 23:50:00 新增夹具路径匹配。
fn is_in_fixture(location: &Location, file: &str) -> bool {
    location.path.to_string_lossy().replace('\\', "/").ends_with(file)
}

/// 查找使用处命令返回夹具函数的使用处，并能按开关包含声明自身。
///
/// [返回] 无；断言失败即停止。
/// 最近修改时间：2026-12-25 23:50:00 新增查找使用处命令用例。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_references_command_returns_usages_of_a_function() {
    let scratch = tempfile::tempdir().expect("临时目录不可用");
    let (host, root) = open_fixture(scratch.path());
    let declaration = root.join(FIXTURE_DEFINITION_FILE);
    let position = Pos::new(FIXTURE_DECLARATION.0, FIXTURE_DECLARATION.1);

    let usages = ide_host::ops::lsp::lsp_references(&host, "main", declaration.clone(), position, false)
        .await
        .expect("查找使用处命令失败");
    assert!(
        usages.iter().all(|location| !is_in_fixture(location, FIXTURE_DEFINITION_FILE)),
        "未包含声明时结果不得落在声明所在文件: {usages:?}"
    );
    assert!(
        usages
            .iter()
            .any(|location| is_in_fixture(location, FIXTURE_USAGE_FILE)
                && location.range.start.line == FIXTURE_USAGE_LINE),
        "使用处应包含 main.go 的 New 调用: {usages:?}"
    );
    let mut test_lines: Vec<u32> = usages
        .iter()
        .filter(|location| is_in_fixture(location, "internal/store/store_test.go"))
        .map(|location| location.range.start.line)
        .collect();
    test_lines.sort_unstable();
    assert_eq!(test_lines, FIXTURE_TEST_USAGE_LINES, "测试文件里的 New 使用处行号不符");

    let with_declaration = ide_host::ops::lsp::lsp_references(&host, "main", declaration, position, true)
        .await
        .expect("包含声明的查找使用处命令失败");
    assert_eq!(with_declaration.len(), usages.len() + 1, "包含声明时应只多出声明本身");
    assert!(
        with_declaration.iter().any(|location| is_in_fixture(location, FIXTURE_DEFINITION_FILE)
            && location.range.start.line == FIXTURE_DEFINITION_LINE),
        "包含声明时结果应落在声明的定义行: {with_declaration:?}"
    );

    host.close_project("main");
}

/// 文档内高亮命令返回夹具函数参数在同一文件里的声明与读取。
///
/// [返回] 无；断言失败即停止。
/// 最近修改时间：2026-12-26 10:00:00 新增文档内高亮命令用例。
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_document_highlights_command_returns_same_file_occurrences() {
    let scratch = tempfile::tempdir().expect("临时目录不可用");
    let (host, root) = open_fixture(scratch.path());
    let declaration = root.join(FIXTURE_DEFINITION_FILE);
    let position = Pos::new(FIXTURE_HIGHLIGHT_POSITION.0, FIXTURE_HIGHLIGHT_POSITION.1);

    let highlights = ide_host::ops::lsp::lsp_document_highlights(&host, "main", declaration.clone(), position)
        .await
        .expect("文档内高亮命令失败");
    assert!(highlights.len() >= 2, "同文件有读取的符号应返回多条高亮: {highlights:?}");
    assert!(
        highlights.iter().any(|h| h.range.start.line == FIXTURE_HIGHLIGHT_POSITION.0),
        "高亮应包含参数声明所在行: {highlights:?}"
    );
    assert!(
        highlights.iter().any(|h| h.range.start.line == FIXTURE_HIGHLIGHT_READ_LINE),
        "高亮应包含参数的读取位置: {highlights:?}"
    );
    assert!(
        highlights.iter().any(|h| h.kind == ide_lsp::types::HighlightKind::Read),
        "参数读取应标记为读类别: {highlights:?}"
    );

    host.close_project("main");
}

/// 命令域已经注册：宿主声明了跳转定义、查找使用处与文档内高亮命令。
///
/// [返回] 无；断言失败即停止。
/// 最近修改时间：2026-12-26 10:00:00 追加文档内高亮命令注册断言。
#[test]
fn the_lsp_domain_is_registered() {
    let dispatcher = ide_host::rpc::Dispatcher::standard();
    assert!(dispatcher.commands().contains(&"lsp_definition"), "宿主必须声明跳转定义命令");
    assert!(dispatcher.commands().contains(&"lsp_references"), "宿主必须声明查找使用处命令");
    assert!(dispatcher.commands().contains(&"lsp_document_highlights"), "宿主必须声明文档内高亮命令");
}
