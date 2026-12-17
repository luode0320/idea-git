<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src-tauri/icons/source/openidea-wordmark-dark.svg">
    <img src="src-tauri/icons/source/openidea-wordmark.svg" alt="OpenIDEA" height="56">
  </picture>
</p>

<p align="center">
  The IDE you know, rebuilt in Rust.
</p>

<p align="center">
  English · <a href="README.zh-CN.md">简体中文</a> · <a href="README.tr.md">Türkçe</a> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/luode0320/idea-git/releases/latest"><b>Download</b></a>
</p>

OpenIDEA is an IntelliJ IDEA-style desktop app with a Rust core. This repository is a Git-only
edition derived from upstream OpenIDEA: it keeps the editor (with diff and merge views), the
project tree, search, settings, viewers and the IDEA keymap, and drops everything outside the
Git workflow — no language servers, debugger, terminal, database or HTTP tooling, plugins or
remote development.

Git is the core of this edition: status, staging, commits, log and history, branches, merge and
rebase, the stash shelf, pull and push. Builds for macOS, Windows and Linux.

## Relationship to upstream

This repository is an independent fork of the upstream OpenIDEA project, trimmed down to the Git
workflow and maintained under its own release channel. The upstream sponsor and community
channels (Discord, QQ and WeChat groups) do not apply to this repository; for issues, feedback
and releases use [this repository's GitHub Issues](https://github.com/luode0320/idea-git/issues)
and the [releases page](https://github.com/luode0320/idea-git/releases).

- Contributing: see [AGENTS.md](AGENTS.md).

## License

[Apache 2.0](LICENSE). Bundled third-party assets are listed in [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

<sub>Not affiliated with JetBrains. IntelliJ IDEA is a trademark of JetBrains s.r.o.</sub>

## 改动日志

2026-12-15 02:56:41 chore: [建立裁剪门禁与基线] 新增 check:trim 残留门禁与 Git 运行态验证清单

2026-12-15 16:10:21 chore: [CYCLE-2 裁剪批次一] 删除五个被裁 crate 并收敛宿主命令域

2026-12-15 17:12:33 chore: [CYCLE-2 裁剪批次二] 删除七个被裁 crate 与对应宿主域

2026-12-15 18:28:48 refactor: [裁剪协作插件与远端终端域] 删除 agent/plugin/github/p4/remote/terminal/pair/web/scaffold 与 mobile

2026-12-15 19:18:00 refactor: [裁剪波次二与 SVN 宿主域] 删除 11 个 crate 并最小化 ide-ssh

2026-12-15 20:05:00 refactor: [裁剪波次三] 删除 ide-http、ide-jvm-inspect 与 ide-run 及宿主对应域

2026-12-15 21:09:54 refactor: [裁剪波次四与五] 删除 ide-build、ide-language、ide-extension 及宿主构建语法依赖

2026-12-15 22:10:41 refactor: [宿主与桌面壳收敛] 裁剪非 Git 命令域与无引用依赖并完成 CYCLE-2 收口

2026-12-15 22:50:22 refactor: [VCS 解耦] 断开 vcs 对工单平台、插件与 P4 的耦合点并固化 CYCLE-3 清单

2026-12-15 23:58:05 refactor: [前端裁剪] 删除被裁功能目录并收敛 feature 注册表

2026-12-16 00:54:29 refactor: [窗口与菜单收敛] 删除已裁窗口与菜单项并保留 Git 相关入口

2026-12-16 01:44:37 refactor: [keymap 与文本目录收敛] 删除已裁动作绑定与死文案 key 并保持双语一致

2026-12-16 08:30:02 refactor: [前端残留清理] 清理非保护面已裁命令调用点与测试

2026-12-16 13:14:49 refactor: [保护面残留清理] 清理保护面已裁命令调用点并提交新绑定

2026-12-16 14:45:30 test: [测试面收敛] 删除非 Git 集成测试并收敛桌面阻塞命令测试

2026-12-16 15:06:00 test: [测试面收敛] 保留 Git e2e 并删除 smoke、evals、perf 与对应脚本

2026-12-16 16:30:00 docs: [文档站删除与 README 改写] 删除 docs 并收敛 README 与产品设计文档

2026-12-16 17:10:00 ci: [CI 与脚本收敛到桌面构建与 Git 测试] 删除非桌面流水线与脚本并收敛构建发布面

2026-12-16 21:55:59 fix: [文本目录清理] 删除过期源文本并保持双语一致

2026-12-16 21:57:24 chore: [残留门禁与残留清理] 修订 check-trim 口径并清理裁剪残留

2026-12-16 21:58:17 refactor: [未使用代码与依赖清理] 按 knip 清理保护面导出与依赖

2026-12-16 21:59:33 refactor: [Rust 清理与格式化] 删除裁剪残留死代码并统一 rustfmt

2026-12-16 22:00:18 test: [e2e 过时用例清理] 删除依赖已裁功能的用例并保留 Git 覆盖

2026-12-16 22:11:41 docs: [CYCLE-5 收口回填] 回填验证矩阵、自审结论与执行台账

2026-12-16 23:51:36 chore: [发布第一版] 推进应用版本到 0.1.61

2026-12-17 00:17:16 docs: [发布版本同步] 将计划文档版本基线更新为 0.1.61

2026-12-17 01:04:30 chore: [更新源切换] 切换到本仓库更新源并配置自有签名密钥

2026-12-17 01:12:45 chore: [发布迁移版本] 推进应用版本到 0.1.62

2026-12-17 01:22:10 fix: [CI 失败修复] 删除未使用依赖并统一前端格式

2026-12-17 02:10:00 docs: [fork 定位声明] 说明本仓库为仅 Git 工作流的独立分支版本

2026-12-17 02:25:00 fix: [发布链路修复] 修复 clippy 警告与发布清单平台判定

2026-12-17 02:40:00 fix: [发布调度修复] 修正 job 级 continue-on-error 表达式

2026-12-17 02:46:23 fix: [发布与 CI 阻断修复] 修复可复用工作流权限链与跨平台 lint

2026-12-17 03:36:20 fix: [macOS 构建与 lint 修复] 删除 PAC 死代码并跳过空 Apple 证书签名

2026-12-17 04:40:34 fix: [发布判定修复] 让发布按构建判定而非工作流结论执行

2026-12-17 10:18:08 chore: [发布验证版本] 推进应用版本到 0.1.63
