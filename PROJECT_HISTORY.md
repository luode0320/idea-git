# PROJECT_HISTORY

## 2026-12-15 同步团队协作规则到 idea-git

- 将 `D:\谷歌云盘\luode-skills\AGENTS.md` 的红线章节追加到 `F:\idea-git\AGENTS.md` 末尾（保留原 OpenIDEA 贡献指南，CRLF，UTF-8 无 BOM），并新建项目三件套最小模板；未运行编译/测试，未执行任何 Git 写历史动作。

## 2026-12-19 恢复 Ctrl 左键跳转到定义（实施计划 v1.7，六个任务全部完成）

- 按 `doc/3-实施/2026-12-18_012547_恢复Ctrl左键跳转定义_实施计划.md` 完成 `CYCLE-01` 至 `CYCLE-03` 六个任务：后端新增最小语言服务器客户端（`crates/ide-lsp/src/jsonrpc.rs`、`uri.rs`、`client.rs`、`servers.rs`），宿主新增语言服务器命令域与项目托管（`crates/ide-host/src/ops/lsp.rs`、`project.rs`），前端新增跳转定义模块并接回动作与扩展（`src/editor/lsp/definition.ts`、`actions.ts`、`index.ts`），裁剪门禁放开语言服务命令域一项并重生成界面绑定文件与命令快照。
- 真实开发模式应用界面操作验证通过：点击 `Bootstrap` 打开 `spotgrid/init.go` 第 26 行，点击 `gin.SetMode` 打开依赖库 `mode.go` 第 58 行，未按修饰键点击不跳转；截图不入库，临时目录与进程已清理。
- 整体回归：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`corepack pnpm typecheck`、`corepack pnpm lint`、`corepack pnpm check:trim` 退出码均为 0；`GIT_CONFIG_NOSYSTEM=1 cargo test --workspace` 退出码 0（1790 通过、0 失败、4 个既有忽略）；直接运行 `cargo test --workspace` 退出码 101，唯一失败 `ide-vcs` 的 `submodule_init` 属本机系统级 `core.autocrlf=true` 的既有环境基线；四个代码规则闸门 0/0/0/1（目录归位子门禁两条既有失败）；四条文档校验与三条标点检查全部 0。
- 新增执行报告 `doc/5-tests/2026-12-19_012824_恢复Ctrl左键跳转定义.md` 与风格回归记录 `doc/6-review/2026-12-19_012824_恢复Ctrl左键跳转定义_TASK-03-1风格回归.md`（`STYLE-06`，结论 `STYLE: PASS`）；计划回写至 v1.7。
- 停在已改动未提交：本轮无提交与推送授权，未执行任何 Git 写历史动作；样本语言之外的语言服务器未实测，不写入已验证结论。

## 2026-12-19 裁剪分支收口固化周期 CYCLE-7（四项未验证项闭合）

- 行尾一致性：新增仓库根 `.gitattributes` 单行 `* text=auto eol=lf`，补齐 `CLAUDE.md` 末尾换行，全量重检出为 LF；`corepack pnpm format:check` 首轮退出码 1 报 9 个 Markdown 文档，用 `npx --no-install oxfmt` 格式化后复跑退出码 0（2078 个文件）。
- 抖动用例：`e2e/gitAnnotateLayout.spec.ts` 三次单跑各 2 项通过、`--repeat-each=10 --workers=2` 20 项通过，判定为磁盘争用环境假失败，未改产品代码与测试。
- 运行态取证：`corepack pnpm dev:app` 启动真实应用，经 Tauri MCP 桥对编辑器、项目树、搜索、设置、查看器、Vim 键位、欢迎页七个非 Git 功能面逐面取证，证据落 `C:/Users/luode/AppData/Local/Temp/t7/evidence/`（46 个 JSON 与 4 张 PNG，截图不入库）。
- 回滚演练：ROLLBACK-0 到 ROLLBACK-6 在临时 worktree 逐条演练并全部闭环；回滚树 `ide-vcs` 518 项、`ide-host --lib` 124 项、`ide-host --test integration` 70 项通过，回滚树 TEST-12 第三轮 19/19 全过；`gen:bindings` 前后 sha256 一致。
- 文档与门禁：计划文档追加 CYCLE-7 段落（不新增标题，标题数与 HEAD 一致）；新增 `doc/5-tests/2026-12-19_041000_OpenIDEA裁剪分支收口固化测试报告.md` 与 `doc/6-review/2026-12-19_041000_OpenIDEA裁剪分支收口固化回归记录.md`（`STYLE: PASS`）；`implementation_cycle`、`style_regression`、`test` 三个 profile 校验、`check_plan_readiness.py --tier full`、`check_punctuation.py --lang zh`、`corepack pnpm check:trim` 退出码均为 0。
- 停在已改动未提交：本轮无提交与推送授权，未执行任何 Git 写历史动作；临时 worktree 已删除，残留进程零。
