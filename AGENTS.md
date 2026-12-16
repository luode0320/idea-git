# OpenIDEA — 贡献指南

本仓库是 OpenIDEA 的裁剪分支：一个只聚焦 Git 工作流的 Rust + Tauri 2 桌面应用。保留的功能面包括编辑器（含差异与合并视图）、项目树、搜索、设置、查看器以及 IDEA 键位；Git 工作流以外的能力已全部移除。视觉风格：灰色边框上的圆角内容岛、低对比度灰色、一个冷色强调色；Islands Light 为默认主题。`src/styles/tokens.css` 是颜色与尺寸指标的权威来源；`DESIGN.md` 与 `PRODUCT.md` 说明设计系统以及产品面向的用户。

## 目录结构

- `crates/ide-*` — 后端 crate，每个 crate 负责一个领域。共享类型依赖 `ide-core`，禁止访问其他 crate 的内部实现。保留的 crate：`ide-cli`、`ide-clipboard`、`ide-command`、`ide-core`、`ide-drag-out`、`ide-fonts`、`ide-host`、`ide-lsp`、`ide-ssh`、`ide-text`、`ide-vcs`、`ide-vfs`、`ide-workspace`。
- `src-tauri/` — 只做胶水层：`state.rs`（AppState / Project）、`commands/<domain>.rs`（仅桌面端命令；`ide-host` 命令的适配器自动派生）、`events.rs`。这里不放领域逻辑。
- `src/bindings.ts` — 由 tauri-specta 生成（`pnpm gen:bindings`），禁止手改。
- `src/platform/` — IPC（`call`、`onIdeEvent`、`nextRequestId`）、action 注册表、键位与分发器、context key / `when` 条件、项目 store。
- `src/workbench/contributions.ts` — 扩展点（工具窗口、状态项、浮层、编辑器类型）与跨 feature 服务（编辑器、工具窗口、通知）。
- `src/ui/` — 设计系统基元。`src/features/<name>/` — 每个 feature 一个目录，导出 `activate()` 并在 `src/features/index.ts` 注册。保留的 feature：`app`、`project-tree`、`search`、`settings`、`vcs`、`viewers`、`vim`、`welcome`（另有 `src/editor/` 下的编辑器与 editor-lsp 模块）。
- `languages/<id>.toml` — 语言定义（检测、注释、LSP、DAP）。
- `crates/ide-host` — `ide-host` 库及其 `src/bin` 下的二进制。
- `e2e/` — Playwright UI 测试（`pnpm e2e`）。`fixtures/` — 用于手动与自动化测试的示例项目。

## 规则

- IPC 坐标：行号从 0 开始，列号/偏移量统一为 **UTF-16**（`ide-core::text`）。
- 每个命令返回 `IdeResult<T>`；内部错误在 crate 边界转换。
- 命令只在实现处声明一次：`ide-host::ops` 中的 `#[command(trust = …)]` 加上所属模块的 `domain!` 列表（Tauri 适配器与绑定自动派生）；仅桌面端命令使用 `#[desktop_command(trust = …)]` 与 `desktop_domain!`。
- 流式数据 → `tauri::ipc::Channel<T>`；可取消操作 → 由 UI 分配 `RequestId` + `cancel_request`。后端 → UI 通知 → 通过 `EventSink` 发送 `IdeEvent`。
- 长任务不得阻塞 UI 线程或 Tauri 命令线程：使用 `spawn_blocking`/rayon，并遵守 `CancellationToken`。
- 前端 feature 之间禁止互相 import，通过 action、contribution 与服务通信。所有用户可触发的行为都是带稳定 id 的 action；默认快捷键位于 `src/platform/keymaps/`。
- 样式：只用 CSS Modules + token（组件中禁止十六进制色值字面量）。内联 SVG 图标取自 `src/ui/icons.tsx`，禁止 emoji。使用真实的 `<button>`/`<input>`；图标按钮要有 `aria-label`。`gap` 在适用时使用 `--space-*` 刻度（`src/styles/tokens.css`，4px 网格）。
- 用户可见文本走文本目录：每条新文案都要同时加入 `src/platform/locales/text/en.json` 与 `zh.json`（由 `textCatalog.test.ts` 强制校验）。其他语言可以缺条目；缺条目时 UI 显示英文，直到译者补上。
- 注释保持稀疏且有目的，跟随周围代码风格。
- 前端代码中的新正则必须能在 WebKit 上运行（不支持后行断言）：由 `src/platform/webkitCompatibility.test.ts` 检查。
- 界面验证优先使用 Tauri MCP；仅在 Tauri MCP 不可用或覆盖不了所需检查时使用 Computer Use。
- `pnpm check:trim` 守卫裁剪残留，必须零命中。

## UX 变更

凡是用户可见或交互方式的改动，外观与行为都必须与 IDE 其他部分保持一致。

- 以 `DESIGN.md`（颜色、字体、布局、组件、该做与不该做）与 `PRODUCT.md`（用户、原则、可访问性）为参照。基于 `src/ui/` 基元与 workbench contribution 构建；已有合适控件、颜色或间距时，不要另造一次性实现。
- 检查改动涉及的所有主题（至少 Islands Light 与 Islands Dark）与窄尺寸场景（例如 Commit 工具窗口默认宽度、小窗口）。长译文不得撑破布局。
- 一切都能用键盘操作；焦点可见，弹层或对话框关闭后落在合理位置。仅图标按钮要有 `aria-label` 与 tooltip。
- 遵循这类 IDE 用户的既有习惯：同一 action 在各视图中名称、位置、快捷键保持一致，不要为已有模式另造新花样。
- 调整页面布局/导航结构或改变默认行为，需先获得维护者决定：在 issue 中提出并打上 `needs-decision` 标签。
- 可用 Impeccable 设计技能做设计评审与打磨；它们读取 `DESIGN.md`、`PRODUCT.md` 与 `.impeccable/`。检测器例外写在 `.impeccable/config.json` 中并注明原因。

## Issue 与 PR

遵循 `.github/pull_request_template.md`：一个 PR 只解决一个问题（解决 issue 时写 `Closes #<n>`），先复现，diff 保持聚焦，描述简短平实。产品决策不明确时 → 打 `needs-decision` 并停止。

每个 PR 都要在 **How it was verified** 中给出评审者无需重跑全部检查即可接受的证据，且证据必须来自分支的最终版本：

| 变更类型                                | 证据                                                                                                   |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| Bug 修复                                | 修复前失败、修复后通过的测试，或精确复现步骤与前后对比结果                                             |
| 可见 UI                                 | 同一状态、同一窗口尺寸的前后截图；改动涉及的每个主题                                                   |
| 交互（多步、拖拽、键盘、焦点）          | 一段短录屏或带编号的截图                                                                               |
| 性能                                    | 同一台机器上的前后数字，以及结果未变的证明                                                             |
| 仅 Windows / Linux                      | 该平台的 CI 任务，以及真机截图或日志                                                                   |
| 后端 / IPC                              | 测试输出；类型变更时重新生成的 `src/bindings.ts`                                                       |
| 设置 / 持久化数据                       | 从上一版本写出的数据启动时的行为                                                                       |
| 文案、文档、重构                        | 运行过的命令；用户可见内容无变化时写 "No visible change"                                               |

截图与录屏附在 PR 描述中，禁止提交进仓库。`pr` skill 有完整检查清单。

## Skills

共享 agent skills 位于 `.agents/skills/`（`.claude/skills/` 链接到它们）：
`pr` 准备 pull request——要跑的检查、按变更类型准备的证据、PR 描述；
`verify` 通过 Tauri MCP 驱动运行中的应用并采集截图证据。

## 命令

- 可选：`mise install` 安装贡献者工具链；`mise tasks` 列出任务别名。不用 mise 时下列直接命令同样可用。
- `pnpm tauri dev` — 以 worktree 隔离方式运行应用。Node 22.x 请使用 22.22.2 或更高版本。`pnpm dev:app` 同时开启全局 Tauri API。`pnpm dev:status` 报告当前 worktree 正在运行的 MCP 桥与实际端口。
- `pnpm build` — 类型检查 + 打包前端。
- `cargo nextest run --workspace`（或 `cargo test`）、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all`。
- `pnpm test`、`pnpm e2e`、`pnpm lint`、`pnpm format:check`、`pnpm knip`、`pnpm typecheck`、`pnpm gen:bindings`、`pnpm check:trim`。
- `pnpm release:prepare <version>` — 发布提交所需的改动：所有地方的 app 版本与 `Cargo.lock`。

## 开 PR 之前

针对你改动的部分，跑 CI 会跑的检查：

- Rust：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo nextest run --workspace`。改动 IPC 类型后，运行 `pnpm gen:bindings` 并提交 `src/bindings.ts`；若与生成结果不一致，CI 会失败。
- 前端：`pnpm typecheck`（vitest 不做类型检查）、`pnpm lint`、`pnpm format:check`、`pnpm knip`、`pnpm test`、`pnpm build`，以及你改动的 feature 对应的全部 `e2e/` spec。
- 新增文本 key：`src/platform/locales/textCatalog.test.ts` 与 `src/platform/i18n.test.ts`。
- 改动 crate 中 `pub fn` 的签名：跑该 crate 的完整 `cargo test`，不要只跑单个测试。
- UI 或运行时行为：在运行中的应用里验证（`.agents/skills/verify`）并收集上述证据（`.agents/skills/pr`）。

## 踩坑提醒

- 运行前端测试子集用 `pnpm vitest run <path>`。`pnpm test -- <path>` 会忽略过滤参数并跑整个套件，耗时数分钟。
- 迭代时不要跑 clippy：`pnpm tauri dev` 本来就会编译。在提交前一次性运行 `cargo fmt --all` + `cargo clippy -p <crate> --all-targets -- -D warnings`。冷缓存可能需要约 5 分钟。长检查一次只跑一个，不要在一条 shell 调用里串联，以免撞上 10 分钟工具超时。
- `pnpm tauri dev` 会做完整的 debug 构建。Clippy 只检查代码，所以 clippy 通过并不能让首次启动变快。

## 并行 worktree

多个 worktree 可以并行开发与运行。

- 每个任务建一个：`git worktree add ../<name> -b <branch> origin/main`，然后在其中 `pnpm install`。
- 用 `pnpm tauri dev` / `pnpm dev:app` 启动，不要用裸的 `pnpm exec tauri dev` 命令行。包装器会为 worktree 派生一个 Vite 端口（被占用则递增），把实际 URL 传给 Tauri，并在同一 worktree 已有启动器时报告已有实例而不是再起一个。HMR 使用该 Vite 端口。
- 调试应用的标识、数据、设置、日志与单实例范围都跟随构建时记录的规范 worktree 路径，与启动时的 cwd 无关。再次启动同一个调试二进制会聚焦已有实例并把路径参数转发过去。不同 worktree 与已安装的 release 可以共存。`--release` 使用普通 release 标识并绕过开发包装器。
- MCP 桥端口是动态的（9223–9322）。用 `pnpm dev:status` 查询，连接上报的端口，校验 identifier/cwd，并显式传入 `appIdentifier: <port>`。不要假定默认 MCP 会话属于当前 worktree。
- 各 worktree 的 Cargo 输出目录保持独立；不要把 `CARGO_TARGET_DIR` 或 `target` 软链指向共享目录。
- 每个 worktree 的首次构建都是冷的（数分钟），`cargo build` 输出约 9 GB；测试、clippy 与增量构建还要更多。避免在同一台机器上同时跑多个重构建。
- 只停止为当前 worktree/会话启动的进程。绝不使用按进程名的大范围杀进程，如 `pkill openidea`。
- 完成后：停止该 worktree 的应用与 dev 会话，删除其构建产物，然后 `git worktree remove ../<name>`。

## 团队协作规则（同步自 luode-skills/AGENTS.md，2026-12-15）

> 本节由 `D:\谷歌云盘\luode-skills\AGENTS.md` 同步而来，只保留适用于本仓库的通用红线与入口；与上方 OpenIDEA 贡献指南同时生效，冲突时按更严格者执行，细则由对应 skill 承担。文中的 skill 名与脚本路径（如 `git-collaboration-rules/scripts/...`、`delivery-rules/scripts/...`）按 `D:\谷歌云盘\luode-skills\` 仓库解析。

### 语言

- 本仓库所有面向用户的自然语言输出——最终回复、中间进度、工具叙述、模型推理——默认一律使用简体中文；代码符号、命令、路径、字段名、报错原文可保留原文。

### Skill 触发与缺失安装

- 按 skill description 主动命中，不依赖用户点名；基于任务内容、工作目录与用户意图判断应加载哪些 skill。
- 知识库根固定为 `D:\谷歌云盘\知识库\`；依赖历史决策或形成可复用经验时命中 `knowledge-flow`，笔记路径写相对该根的裸相对路径。
- 规则文件提到某个 skill 而当前环境确实没有时，默认从 `https://github.com/luode0320/luode-skills` 安装到当前项目本地 `skills/` 目录，安装后回读 `SKILL.md` 确认落地完整；命令以 `.system/skill-installer/scripts/install-skill-from-github.py` 为准（`--repo luode0320/luode-skills --path <skill目录名> --dest <项目 skills 目录>`）。
- 用户级 skill 目录（如 `~/.dsh/skills/`、`~/.claude/skills/`）完全授权，可随时读取、修改、新增、删除、同步；该豁免不覆盖目录之外的项目代码与数据。

### 会话与上下文

- 会话开始与上下文压缩续做后，读当前平台规则文件与项目根 `PROJECT_CURRENT.md`、`PROJECT_MEMORY.md`，恢复目标、阶段、约束与许可状态；`PROJECT_HISTORY.md` 仅在历史追问、状态不足或真实卡点时窄读。
- 当前状态写 `PROJECT_CURRENT.md`，稳定规则写 `PROJECT_MEMORY.md`，历史事件写 `PROJECT_HISTORY.md`，三者不互相替代；`PROJECT_CURRENT.md` 覆盖式保存当前目标、范围、状态、已完成、待办、阻断、验证与交接点，UTF-8 不超过 51,200 字节。
- 压缩摘要只是线索不作事实来源；缺继续任务所需的近期事实时，从近 3 天的 `doc/`、git 提交与项目文档补取。
- 长任务的完整状态写进 `doc/3-实施/` 的计划文档，`PROJECT_CURRENT.md` 只留当前交接点。

### 严禁脑补工具调用与结果

- 任何对文件、命令、搜索、网络的读取与执行，通过真实工具调用完成；禁止在回复正文里编写伪调用文本，禁止凭记忆想象文件内容当作已读取结果。
- 引用文件内容、行号、函数名、配置值前取自本轮真实工具返回；未真实读取不得断言具体代码或数据。

### 严禁自动提交 Git

- 绝对禁止在用户未于「当前这轮消息」显式提出提交的前提下，执行任何写入仓库历史的 Git 动作（`git commit`、`git commit --amend`、`git push`、`git rebase`、`git merge --no-ff` 等）。
- 「显式提出提交」指用户在当前这轮消息里明确表达提交/推送意图；仅完成代码改动、任务收尾或上一轮提交过，都不构成本轮提交授权；缺少当轮显式授权时停在「已改动未提交」状态并提示用户。
- 只读盘点命令（`git status`、`git diff`、`git log`）不受限制。提交前按 `git-collaboration-rules` 执行 pre/post gate 并留证据。
- `luode-skills` 仓库「提交即推送」的项目级默认例外只适用于该仓库，本仓库不继承；本仓库推送需当轮另行明确授权。

### 代码项目提交前编译闸门

- 本仓库根命中 `Cargo.toml`、`tsconfig.json` 与定义了 `build` 脚本的 `package.json`，提交 git 前必须分别跑通最基本编译；编译失败、超时（默认 600 秒，可用 `COMPILE_GATE_TIMEOUT` 覆盖）或所需工具链缺失一律阻断提交，不得用 `--no-verify`、临时移走标记文件等方式绕过。
- 编译入口以 `git-collaboration-rules/references/baseline-compile-gate.md` 为唯一依据；编译通过只证明能编译，不等于功能、接口或页面已验证可用。

### 跨项目写入红线

- 当前会话默认只能修改本会话绑定的当前项目；其他项目代码与文件默认只读，同级兄弟项目允许读取代码、配置、文档及 `git log` / `git show` / `git status` 只读盘点。
- 确需写入其他项目（例如从本仓库会话改 `D:\谷歌云盘\luode-skills`）时走会话级跨项目写入授权 `WRT-*`：写明目标项目名称与绝对路径、授权范围、操作类型、目标分支与 commit、改动意图、验证方式与回滚方案，用户当轮显式确认后对项目 + 范围 + 操作类型在该会话内持续有效。
- 授权不覆盖的独立红线仍按各章执行；读取其他项目不等于获得其运行环境授权。

### 本地连接调试测试红线

- 环境隔离只针对 MySQL：Agent 连接 MySQL 时只能使用项目已有的 local 配置（如 `config_local*`、`.env.local`、`.env.development`），不得直接使用 test / prod 等非 local 配置中的 MySQL 连接信息。
- 其他数据库、缓存、消息队列、HTTP/RPC、前后端服务和外部官方接口无需环境隔离，可按任务需要连接。

### 测试不得污染生产代码红线

- 完全禁止为了测试目的改动生产代码；测试夹具、静态样本与构造逻辑一律放在根 `test/` 的源码镜像目录；禁止新增仅测试调用的函数、字段、分支或第二入口。
- 生产代码改动收口前与提交前跑 `python test-strategy-rules/scripts/scan_test_pollution.py --root . --diff-only`；`POLLUTION: FAIL` 阻断收口与提交。

### 凭据与服务器信息默认存知识库

- 密钥、密码、token、私钥、连接串，以及 SSH / 服务器连接信息（主机、端口、账号、跳板机、面板地址）的默认落点是知识库 `60-Secrets/`，不是项目代码、配置或本地笔记。
- 按 `knowledge-flow` 凭据路由执行：查 `60-Secrets/_SECRETS_INDEX.md` 定位文件后按路径取原值，禁止先在全库搜索；禁止在日志、错误、测试证据、终端输出、Agent 回复、会话交接与自动摘要中回显凭据原值；指代写 `<见 60-Secrets/<文件名>>`。

### 文件编码与写入

- 新增或修改注释默认使用中文；所有代码、文档、配置、脚本、测试资产与生成类文本文件新增或修改时默认 UTF-8、无 BOM、LF，禁止 GBK / ANSI / 系统默认编码落盘（本文件同步时沿用仓库现有 CRLF 换行）。
- 命令行写文件显式指定 UTF-8；禁止用未确认编码的 `>`、`>>`、默认 `Out-File`、默认 `Set-Content` 写入中文、代码、Markdown、JSON、YAML、脚本或规则文件。
- 写入后回读关键文件并检查 `git diff`，确认无乱码、编码未漂移、换行未被批量转换。

### 工程产物与收口

- 正式研发产物落点与命名按 `artifact-storage-rules`：活动子目录为 `doc/1-架构/`、`doc/2-需求/`、`doc/3-实施/`、`doc/4-bugs/`、`doc/5-tests/`、`doc/6-review/`，文件用 `YYYY-MM-DD_HHmmss` 前缀并保留来源对象标识；`doc/6-审查/` 与 `doc/7-验收/` 仅历史只读兼容。
- 文档落盘后运行 `python delivery-rules/scripts/validate_engineering_docs.py` 对应 profile，机器校验失败不得用口头说明替代。
- 代码实现规则的判据、子门禁与退出码语义见 `code-conventions-rules`；聚合门禁为 `python -B git-collaboration-rules/scripts/code_rules_gate.py --root . --diff-only`，提交前按 `git-collaboration-rules` 的 pre/post gate 执行。
- Windows 下普通仓库命令优先 Git Bash / bash，PowerShell 只用于 `.ps1`、Windows 专用 cmdlet 或编码初始化；WSL 文件系统内的编译、运行、测试用 `wsl.exe --cd <dir> <command>`。
- AI 输出统一使用 Markdown，不依赖 HTML 渲染；代码围栏只用于真实代码、命令、配置、日志等保真内容。
- 收口前清理执行中生成的临时脚本、文件、目录、服务与后台任务并回读验证；用户说「结束 / 停止 / 到此为止 / 不要继续」时立即停止自动继续和扩散输出，只给最小收口结论。
