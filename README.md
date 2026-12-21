<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src-tauri/icons/source/gitidea-wordmark-dark.svg">
    <img src="src-tauri/icons/source/gitidea-wordmark.svg" alt="GitIDEA" height="64">
  </picture>
</p>

<p align="center">
  <strong>The IDE you know, rebuilt in Rust — focused on the Git workflow.</strong>
</p>

<p align="center">
  English · <a href="README.zh-CN.md">简体中文</a> · <a href="README.tr.md">Türkçe</a> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/luode0320/idea-git/releases/latest"><b>Download the latest release</b></a>
  · Current version <code>0.1.68</code>
</p>

---

## What is GitIDEA

GitIDEA is a desktop IDE built on Rust and Tauri 2 for developers who already know their way around IntelliJ IDEA. It keeps IDEA's keymap, tool windows and search-everything habits, and pairs them with a complete interface for working with local Git repositories.

Compared with upstream OpenIDEA, this repository is an independent branch focused on the Git workflow: status, commits, history, branches and merges, along with the editor, project tree, search, viewers and terminal that support them. It does not try to be an everything-in-one IDE.

## Features

### Git workflow (core)

- **Local changes**: file status and staging, changelists, commit dialog (per-file and per-hunk inclusion, commit checks, amend)
- **Commit history**: branch graph, commit details, file history, Blame / Annotate, filtering by branch, path and author
- **Branches and remotes**: create, switch, rename and delete branches; compare branches; fetch, pull and push; push inspection and tag pushing
- **Merge and rebase**: three-pane merge editor, merge conflict dialog, interactive rebase plan
- **Stash shelf and patches**: stash list and unstash, apply patch
- **Worktrees and submodules**: create and open worktrees, submodule rollback

### Editor and navigation

- CodeMirror 6 editor with diff and merge views, and image diffs
- Go to definition (Ctrl/Cmd + click), inline blame, change markers and in-commit navigation
- Line numbers, folding, multi-cursor, find and replace

### Workspace and tool windows

- Project tree, global search and replace, bookmarks, recent files, structure view
- Built-in terminal in the bottom tool window (PTY sessions, xterm rendering)
- SSH connection management and terminal sessions, with Git credential prompts
- File viewers: text, images, audio/video, Markdown / MDX previews (Mermaid, math), reStructuredText, hex

### Themes and UI

- Built-in themes: Islands Dark (default), Islands Light, High Contrast, Solarized Light, Solarized Dark, with an option to follow the OS's light or dark mode
- Design tokens for colours and spacing; import IntelliJ themes and `.icls` colour schemes
- Default keymap matches IDEA, with built-in VS Code, Eclipse, NetBeans and ReSharper keymaps

## Supported platforms

| Platform      | Architectures                      |
| ------------- | ---------------------------------- |
| macOS 11+     | Apple Silicon (arm64), Intel (x64) |
| Windows 10/11 | x64, arm64                         |
| Linux         | x64, arm64                         |

Release builds ship an updater manifest, so the app can check for updates in place.

## Getting started

### Users

Download the installer for your platform from [Releases](https://github.com/luode0320/idea-git/releases/latest). On first launch GitIDEA opens the welcome page, where you can open a local folder or clone a remote repository.

### Developers

Requirements: Rust 1.96+, Node.js 22+, pnpm 11+ (`mise install` can provision the toolchain).

```bash
pnpm install          # install frontend dependencies
pnpm tauri dev        # launch the desktop app (worktree-isolated, port auto-assigned)
pnpm build            # typecheck and bundle the frontend
```

### Common checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace

pnpm typecheck
pnpm lint
pnpm format:check
pnpm knip
pnpm test
pnpm build
pnpm e2e
```

After changing IPC types, run `pnpm gen:bindings` and commit `src/bindings.ts`; `pnpm check:trim` guards against leftovers from removed features.

## Project layout

| Path            | Description                                                               |
| --------------- | ------------------------------------------------------------------------- |
| `crates/ide-*`  | Rust backend, one crate per domain (`ide-vcs`, `ide-host`, `ide-core`, …) |
| `src-tauri/`    | Tauri desktop shell and IPC glue layer                                    |
| `src/`          | Frontend workbench (React + CSS Modules)                                  |
| `src/features/` | Features, each exporting `activate()`                                     |
| `languages/`    | Language definitions (detection, comments, syntax support)                |
| `e2e/`          | Playwright UI tests                                                       |
| `fixtures/`     | Sample and test projects                                                  |

## Relationship to upstream

This repository is an independent branch of the upstream OpenIDEA project: it keeps the editor (with diff and merge views), project tree, search, settings, viewers and IDEA keymap, focuses on the Git workflow, and is released under its own channel. The upstream sponsor and community channels (Discord, QQ and WeChat groups) do not apply here; for issues, feedback and releases use [this repository's GitHub Issues](https://github.com/luode0320/idea-git/issues) and the [releases page](https://github.com/luode0320/idea-git/releases).

## Contributing

- Contributing guide: [CONTRIBUTING.md](CONTRIBUTING.md)
- Development rules and commands: [AGENTS.md](AGENTS.md)
- Design system: [DESIGN.md](DESIGN.md), [PRODUCT.md](PRODUCT.md)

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
