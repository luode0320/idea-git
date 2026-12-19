# PROJECT_MEMORY

## 项目事实（2026-12-15 只读盘点核实）

- 仓库定位: `F:\idea-git` 是 OpenIDEA 的 fork（`git@github.com:luode0320/idea-git.git`），Rust + Tauri 2 桌面 IDE，上游为 `l0ng-ai/openidea`（Apache-2.0）。
- 后端结构: Cargo workspace `members = ["crates/*", "src-tauri", "mobile"]`；`crates/ide-*` 每个领域一个 crate，依赖 `ide-core` 共享类型；`src-tauri/` 仅胶水层（`state.rs`、`commands/<domain>.rs`、`events.rs`）；`crates/ide-host` 为 `openidea-server` 与插件 CLI，命令通过 `#[command]` + `domain!` 派生 Tauri adapter / server handler / bindings。
- 前端结构: React + CSS Modules，`src/features/<name>/` 各导出 `activate()` 并在 `src/features/index.ts` 注册；feature 之间不互相 import，通过 actions / contributions / services 通信；`src/bindings.ts` 由 `pnpm gen:bindings` 生成，禁止手改。
- VCS 相关代码面（只读统计）: `crates/ide-vcs` 46 个 rs 文件约 27,696 行；`crates/ide-svn` 8 文件约 8,302 行；`crates/ide-p4` 6 文件；`crates/ide-github` 4 文件；`ide-vcs` 被 `ide-host`、`src-tauri`、`ide-agent`、`ide-github`、`ide-svn`、`ide-p4`、`ide-scaffold` 依赖。前端 `src/features/vcs` 599 个 ts/tsx/css 文件（ts/tsx 约 133,066 行），另含 `src/features/github`。壳命令 `src-tauri/src/commands/vcs.rs`（25 行，调用 `ide_host::ops::vcs`）。
- 官方规则文件: `AGENTS.md`（已追加同步自 luode-skills 的团队协作规则章节）记录 OpenIDEA 硬约束（IPC UTF-16 坐标、`IdeResult`、`#[command(trust=…)]`、text catalog 双语、WebKit 15.4、设计 tokens、feature 不互 import、键盘可达 action 等）与构建/校验命令（`cargo fmt/clippy/nextest`、`pnpm typecheck/lint/format:check/knip/test/build/e2e/gen:bindings` 等）。
- 文档目录: `docs/` 是 OpenIDEA 官方 Mintlify 文档站（`docs.json`、`en/`、`zh/`），不是研发计划落点；研发产物按 `artifact-storage-rules` 落 `doc/1-架构/` 至 `doc/6-review/`。
- 约定: 2026-12-15 用户确认剥离方向为「在 idea-git 内裁掉非 Git 模块，只留 Git 操作」，计划落点为 `F:\idea-git\doc\`。
- 行尾规则（2026-12-19 CYCLE-7）: 仓库根 `.gitattributes` 为单行 `* text=auto eol=lf`；本机 `core.autocrlf=true`，全量重检出后跟踪文件为 LF；行尾统计用 Node 按字节判断。
