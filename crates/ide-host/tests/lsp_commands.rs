//! 宿主跳转定义命令的接口级测试。
//!
//! 用例打开仓库内的 Go 夹具，对跨文件调用点发起定义请求，断言命令返回的位置
//! 指向另一个文件里的定义行；项目关闭后断言语言服务器子进程不再存活。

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

/// 命令域已经注册：宿主声明了跳转定义命令。
///
/// [返回] 无；断言失败即停止。
/// 最近修改时间：2026-12-18 14:35:00 新增命令域注册用例。
#[test]
fn the_lsp_domain_is_registered() {
    let dispatcher = ide_host::rpc::Dispatcher::standard();
    assert!(dispatcher.commands().contains(&"lsp_definition"), "宿主必须声明跳转定义命令");
}
