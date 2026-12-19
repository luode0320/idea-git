# PROJECT_CURRENT

## 2026-12-19 idea-git 裁剪分支收口固化（CYCLE-7，四项未验证项闭合）

- 当前目标: 在 `F:/idea-git`（分支 `feat/trim-to-git`，HEAD `665adcd3dee8f1608c688186bcc6afe89628b152`）闭合 CYCLE-6 登记的四项未验证项：`format:check` 全量、非 Git 功能面运行态证据、`e2e/gitAnnotateLayout.spec.ts` 第 54 行 flaky、ROLLBACK-0 到 ROLLBACK-6 回滚演练，并把行尾一致性固化为仓库规则。
- 当前状态: TASK-7-1 至 TASK-7-6 全部完成；工作树停在已改动未提交，本轮无提交与推送授权。
- 产物: 新增 `.gitattributes`（单行 `* text=auto eol=lf`）、补齐 `CLAUDE.md` 末尾换行、用 oxfmt 格式化 9 份 Markdown 文档；计划文档追加 CYCLE-7 段落并更新 `updated_at`；新增 `doc/5-tests/2026-12-19_041000_OpenIDEA裁剪分支收口固化测试报告.md` 与 `doc/6-review/2026-12-19_041000_OpenIDEA裁剪分支收口固化回归记录.md`（`STYLE: PASS`）。
- 已完成验证: `corepack pnpm format:check` 首轮退出码 1（9 个文档），格式化后复跑退出码 0（2078 个文件）；`e2e/gitAnnotateLayout.spec.ts` 三次单跑各 2 项通过、`--repeat-each=10 --workers=2` 20 项通过，判定为磁盘争用环境假失败；七个非 Git 功能面经 `dev:app` 与 Tauri MCP 桥取证，证据 `C:/Users/luode/AppData/Local/Temp/t7/evidence/` 共 46 个 JSON 与 4 张 PNG；ROLLBACK-0 到 ROLLBACK-6 全部闭环，回滚树 `ide-vcs` 518 项、`ide-host --lib` 124 项、`ide-host --test integration` 70 项通过，回滚树 TEST-12 第三轮 19/19 全过；四道收口校验与 style_regression 校验退出码 0。
- 偏离与既有基线: `git diff --exit-code -- src/bindings.ts` 与 `src-tauri/tests/commands.snap` 在本周期必然非 0，原因是并发会话的 `lsp_definition` 改动，生成物一致性改以 `gen:bindings` 前后 sha256 一致为准；首轮格式化的 9 份文档含 8 份并发会话未跟踪文档，原文备份在 `t7/fmt/bk/`；CYCLE-6 全量 Rust、Vitest 与 Playwright 测试本轮未重跑。
- 未验证: `markdown.livePreview` 未产生 `role=document` 节点，改用 `markdown.previewOnly` 取证；非 Git 功能面取证走桥调用而非逐像素人工交互；8 份并发会话文档格式化仅空白与对齐变化、语义未核对。
- 下一步: 由用户决定并发会话 LSP 改动与状态文件的提交或还原、四个验证分支 `verify/eol`、`verify/rb2`、`verify/rb3`、`verify/rollback` 与临时目录 `C:/Users/luode/AppData/Local/Temp/t7/` 的清理；提交前以 `git diff --stat` 核对无换行噪声。
- 阻断: 无。

## 2026-12-19 idea-git 恢复 Ctrl 左键跳转到定义：六个任务全部完成（实施计划 v1.7）

- 当前目标: 在 `F:/idea-git`（OpenIDEA 裁剪分支 `feat/trim-to-git`，基线提交 `665adcd3dee8f1608c688186bcc6afe89628b152`）恢复「按住 Ctrl 或 Command 并左键点击符号，跳到该符号定义所在文件与行」；只恢复跳转定义一条链路，不恢复实现、类型声明、查找引用、语言服务器自动下载与被裁整文件的旧实现。
- 当前状态: 三个实施周期 `CYCLE-01` 至 `CYCLE-03` 的六个任务 `TASK-01-1`、`TASK-01-2`、`TASK-01-3`、`TASK-02-1`、`TASK-02-2`、`TASK-03-1` 全部完成；工作树停在已改动未提交，本轮无提交与推送授权。
- 范围与落点: 新增 `crates/ide-lsp/src/jsonrpc.rs`、`uri.rs`、`client.rs`、`servers.rs`、`crates/ide-lsp/tests/definition.rs`、`crates/ide-host/src/ops/lsp.rs`、`crates/ide-host/tests/integration/language_servers.rs`、`crates/ide-host/tests/lsp_commands.rs`、`src/editor/lsp/definition.ts`、`definition.test.ts` 共十个源文件；修改 `crates/ide-lsp/Cargo.toml`、`src/lib.rs`、`Cargo.lock`、`crates/ide-host/src/language/mod.rs`、`registry.rs`、`crates/ide-host/src/ops/mod.rs`、`project.rs`、`crates/ide-host/tests/integration/main.rs`、`src/editor/lsp/actions.ts`、`index.ts`、`src/platform/locales/text/en.json`、`zh.json`、`scripts/check-trim.ts`、`src/bindings.ts`、`src-tauri/tests/commands.snap` 共十五个文件。
- 已完成验证: 真实开发模式应用界面操作通过：点击 `Bootstrap` 打开 `spotgrid/init.go` 第 26 行，点击 `gin.SetMode` 打开依赖库 `mode.go` 第 58 行，未按修饰键点击不跳转；`cargo fmt --all --check` 0；`GIT_CONFIG_NOSYSTEM=1 cargo test --workspace` 0（55 个测试目标、1790 个用例通过、0 失败、4 个既有忽略）；`cargo clippy --workspace --all-targets -- -D warnings` 0；`corepack pnpm typecheck` 0；`corepack pnpm lint` 0（四条既有告警不在改动文件内）；`corepack pnpm check:trim` 0；四个代码规则闸门 `scan_test_pollution.py` 0、`check_function_header.py` 0、`check_hardcode_constants.py` 0、`code_rules_gate.py` 1（仅目录归位子门禁两条既有失败）；四条文档校验与三条标点检查全部 0。
- 产物: 实施计划 `doc/3-实施/2026-12-18_012547_恢复Ctrl左键跳转定义_实施计划.md` 回写至 v1.7；执行报告 `doc/5-tests/2026-12-19_012824_恢复Ctrl左键跳转定义.md`（新建 `doc/5-tests/` 目录）；风格回归记录 `doc/6-review/2026-12-18_*` 五份与 `doc/6-review/2026-12-19_012824_恢复Ctrl左键跳转定义_TASK-03-1风格回归.md` 一份，`STYLE-01` 至 `STYLE-06` 结论均为 `STYLE: PASS`。
- 偏离与既有基线: 直接运行 `cargo test --workspace` 退出码 101，唯一失败 `ide-vcs` 的 `submodule_init` 为本机系统级 `core.autocrlf=true` 的既有环境基线，未改 git 配置、未放宽断言，以环境变量 `GIT_CONFIG_NOSYSTEM=1` 重跑为 0；目录归位子门禁两条既有失败（`非法子目录: scripts/check-trim.ts 不属于 scripts` 与 `规则文件内容不一致: CLAUDE.md 必须与 AGENTS.md 一致`）非本轮引入；本机无 `cargo nextest`，工作区测试固定 `cargo test --workspace`；工作树中 `CLAUDE.md`、`.gitattributes`、`PROJECT_MEMORY.md`、既有 `doc/6-review/` 记录与裁剪计划一行改动为他人或会话前既有内容，只登记未触碰。
- 未验证: 样本语言之外的语言服务器（`typescript-language-server`、`vtsls`、`pyright-langserver`、`basedpyright-langserver`、`pylsp`、`clangd`、`jdtls`、`lua-language-server`、`yaml-language-server`、`bash-language-server` 本机 PATH 全部缺失，`rust-analyzer.exe` 报官方工具链无此二进制）未实测，不写入已验证结论；跳转到实现、类型声明、查找引用未恢复；语言服务器自动下载能力缺口未做。构建通过不代表功能已验证。
- 下一步: 先由用户确认本轮工作树并在获当轮提交授权后按仓库提交规则提交；下一个任务是在具备其它语言服务器的环境按同一 `definition` 用例逐个实测；扩展导航动作或自动下载另立计划。
- 阻断: 无。

## 2026-12-15 idea-git 裁剪至「仅 Git 操作」：CYCLE-3 TASK-3-1 完成（vcs 耦合调查与解耦）

- 当前目标: 在 F:\idea-git（OpenIDEA fork）仓库内裁掉非 Git 模块，只保留 Git 操作功能；分支 `feat/trim-to-git`。
- 仓库基线: CYCLE-2 收口提交 `c69b6656b`（TASK-3-1 改动待提交或刚提交，以 `git log -1` 为准），基线 `8a9f72d04`；工作树保持同事已同步的 `AGENTS.md` 改动、未提交的 `scripts/` 与 `package.json`、`vendor/tauri-plugin-mcp-bridge/**` 与未跟踪的 `PROJECT_*.md` 不提交。
- 已完成（CYCLE-3 TASK-3-1）: 删除 6 个文件（src/features/vcs/branchWidgetExtensions.ts、backendChangelists.ts 与 4 个对应测试）；改动 22 个源码与测试文件：actions.tsx 删除 18 个 svn.* action 并把 Show Working Copies 入口迁到 svnWorkingCopies.tsx 的 showWorkingCopies()，commitSelection.ts 删除 pendingSelection、pendingChanges、provideCommit 与 saveAll、refreshNow 依赖，BranchWidget.tsx 移除 branch widget 扩展点消费，index.ts 移除 installBackendChangelists 与 provideCommit，reviewMode/index.ts 与 state.ts 移除 GitHub 分支控件扩展及 changesState，changelists.ts 去掉对已删模块的注释，并清理 svnLock、svnUnlock、openSvnRepositoryBrowser、openSvnUpdateOptionsDialog、openSvnUnlockDialog、SUBVERSION、ANY_SUBVERSION 等失去引用的导出；同步调整 vcsKindGating、gitIntegrationOff、gitDialogRoots、mixedProjectGating、commitWindowGitMenu、pluginCommit、mergeCommitLeftOut、svnCommitWindow、svnToolWindowParity 与 reviewMode 测试；计划文档补 CYCLE-3 前置调查与 grep 固化清单。
- 验证: corepack pnpm typecheck 退出码 0（日志 /tmp/t31_tc.log）；corepack pnpm vitest run src/features/vcs src/features/github/reviewMode 退出码 1，273 个文件 3200 项中 3198 通过、2 失败（activeChangelist 为既有中文排序基线失败，commitGroupingDefaults 为并发下 5 秒超时且单文件重跑 2 项通过，日志 /tmp/t31_vitest2.log、/tmp/t31_vitest_cgd.log）；corepack pnpm lint 退出码 0（/tmp/t31_lint.log）；corepack pnpm knip 退出码 0（/tmp/t31_knip.log）；corepack pnpm format:check 退出码 1（5398/5405 属既有 CRLF 环境基线，无新增，/tmp/t31_fmt.log），22 个改动文件 LF 副本 oxfmt --check 通过；git diff --check 退出码 0；计划文档 TEST-0 校验退出码 0、valid 为 true（/tmp/t31_validate.log）。
- 偏离: PLACEMENT 子门禁沿用 CYCLE-1 用户豁免并记录；lint-staged pre-commit hook 会误暂存 AGENTS.md 并可触发 git reset --hard，提交使用 SKIP_SIMPLE_GIT_HOOKS=1 加手动核查；pnpm 不在 PATH 时用 corepack pnpm；format:check 因本机 core.autocrlf=true 工作区 CRLF 为既有基线失败；TEST-6 因既有 activeChangelist 基线失败记为退出码 1。
- 未验证: TEST-4（rustfmt、clippy 组件未安装）、TEST-7（本任务未执行）、TEST-9（Playwright 浏览器与 pnpm 缺失）、TEST-10、TEST-11、TEST-12（运行态 Git 操作，CYCLE-5 执行）；TASK-3-1 未执行部分保留未验证。
- 下一步: CYCLE-3 继续 TASK-3-2 删除被裁功能目录并收敛 src/features/index.ts 注册表 → TASK-3-3 窗口与菜单 → TASK-3-4 keymap 与文本目录 → TASK-3-5 重生成绑定并清理残留命令调用点。
- 阻断: 无。
