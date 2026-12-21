<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src-tauri/icons/source/gitidea-wordmark-dark.svg">
    <img src="src-tauri/icons/source/gitidea-wordmark.svg" alt="GitIDEA" height="64">
  </picture>
</p>

<p align="center">
  <strong>熟悉的 IDE 体验，用 Rust 重新打造——聚焦 Git 工作流。</strong>
</p>

<p align="center">
  简体中文 · <a href="README.md">English</a> · <a href="README.tr.md">Türkçe</a> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/luode0320/idea-git/releases/latest"><b>下载最新版本</b></a>
  · 当前版本 <code>0.1.68</code>
</p>

---

## 这是什么

GitIDEA 是一个基于 Rust 与 Tauri 2 的桌面 IDE，面向已经习惯 IntelliJ IDEA 操作方式的开发者。它保留了 IDEA 的键位、工具窗口和「随处搜索」习惯，同时围绕 Git 工作流提供一套完整的本地仓库操作界面。

与上游 OpenIDEA 相比，本仓库是独立的「Git 工作流优先」分支：专注于仓库状态、提交、历史、分支与合并等日常操作，并配套编辑器、项目树、搜索、查看器与终端，不追求把 IDE 做成大而全的瑞士军刀。

## 功能特性

### Git 工作流（核心）

- **本地变更**：文件状态与暂存区管理、变更列表（changelist）、提交对话框（支持按文件/按块包含、提交检查、修订提交）
- **提交历史**：分支图、提交详情、文件历史、Blame / Annotate、按分支/路径/作者筛选
- **分支与远程**：创建/切换/重命名/删除分支、比较分支、Fetch / Pull / Push、推送预检与标签推送
- **合并与变基**：三栏合并编辑器、合并冲突对话框、交互式变基计划
- **Stash 架与补丁**：Stash 列表与取消暂存、应用补丁
- **Worktree 与子模块**：新建/打开 worktree、子模块回滚

### 编辑器与导航

- 基于 CodeMirror 6 的编辑器，支持差异对比视图、合并视图、图片差异
- 跳转定义（Ctrl/Cmd + 左键）、行内 Blame、变更标记与提交内导航
- 文件行号、折叠、多光标、查找替换等常用编辑能力

### 工作区与工具窗口

- 项目树、全局搜索与替换、书签、最近文件、结构视图
- 底部内置终端（PTY 会话、xterm 渲染）
- SSH 连接管理与终端会话，配合 Git 凭据提示
- 文件查看器：文本、图片、音视频、Markdown / MDX 预览（含 Mermaid、数学公式）、reStructuredText、十六进制

### 主题与界面

- 内置主题：Islands Dark（默认）、Islands Light、High Contrast、Solarized Light、Solarized Dark，可跟随系统明暗
- 设计令牌统一管理颜色与间距，支持导入 IntelliJ 主题与 `.icls` 配色方案
- 默认键位与 IDEA 一致，另内置 VS Code、Eclipse、NetBeans、ReSharper 等键位方案

## 支持平台

| 平台          | 架构                               |
| ------------- | ---------------------------------- |
| macOS 11+     | Apple Silicon (arm64)、Intel (x64) |
| Windows 10/11 | x64、arm64                         |
| Linux         | x64、arm64                         |

发布产物包含自动更新清单，安装后可在应用内检查更新。

## 快速开始

### 用户

从 [Releases](https://github.com/luode0320/idea-git/releases/latest) 下载对应平台的安装包并运行。首次启动后会进入欢迎页，可打开本地目录或克隆远程仓库。

### 开发者

环境要求：Rust 1.96+、Node.js 22+、pnpm 11+（约可使用 `mise install` 安装工具链）。

```bash
pnpm install          # 安装前端依赖
pnpm tauri dev        # 启动桌面应用（worktree 隔离，自动分配端口）
pnpm build            # 类型检查并打包前端
```

### 常用检查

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

改动 IPC 类型后需运行 `pnpm gen:bindings` 并提交 `src/bindings.ts`；`pnpm check:trim` 用于校验已裁剪功能无残留。

## 项目结构

| 路径            | 说明                                                                       |
| --------------- | -------------------------------------------------------------------------- |
| `crates/ide-*`  | Rust 后端，每个 crate 负责一个领域（`ide-vcs`、`ide-host`、`ide-core` 等） |
| `src-tauri/`    | Tauri 桌面壳与 IPC 胶水层                                                  |
| `src/`          | 前端工作台（React + CSS Modules）                                          |
| `src/features/` | 按功能划分的 feature，各自导出 `activate()`                                |
| `languages/`    | 语言定义（检测、注释、语法支持）                                           |
| `e2e/`          | Playwright UI 测试                                                         |
| `fixtures/`     | 示例与测试用项目                                                           |

## 与上游的关系

本仓库是上游 OpenIDEA 项目的独立分支版本：在保留编辑器（含差异与合并视图）、项目树、搜索、设置、查看器与 IDEA 键位的基础上，聚焦 Git 工作流并自行发布维护。上游的赞助商与社区渠道（Discord、QQ 群、微信群）不适用于本仓库；问题反馈与版本发布请走 [本仓库 GitHub Issues](https://github.com/luode0320/idea-git/issues) 与 [Releases 页面](https://github.com/luode0320/idea-git/releases)。

## 贡献

- 贡献指南：[CONTRIBUTING.md](CONTRIBUTING.md)
- 开发规范与命令：[AGENTS.md](AGENTS.md)
- 设计系统：[DESIGN.md](DESIGN.md)、[PRODUCT.md](PRODUCT.md)

## 许可证

[Apache 2.0](LICENSE)。随附的第三方资源列在 [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) 中。

<sub>与 JetBrains 无关联。IntelliJ IDEA 是 JetBrains s.r.o. 的商标。</sub>
