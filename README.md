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
  <a href="https://github.com/l0ng-ai/openidea/releases/latest"><b>Download</b></a>
  &nbsp;·&nbsp;
  <a href="https://openidea.sh">Website</a>
  &nbsp;·&nbsp;
  <a href="https://openidea.sh/en/introduction">Docs</a>
  &nbsp;·&nbsp;
  <a href="#benchmark">Benchmark</a>
  &nbsp;·&nbsp;
  <a href="#plugins">Plugins</a>
  &nbsp;·&nbsp;
  <a href="#community">Community</a>
</p>

https://github.com/user-attachments/assets/234dd54c-1255-4b3a-b35c-533d78d737c0

OpenIDEA brings the IntelliJ IDEA way of working — its keymap, its tool windows,
its search-everything habits — to a native app with a Rust core.

Editor, code insight, debugger, Git, terminal, database and HTTP clients,
for 60+ languages. Builds for macOS, Windows and Linux.

On macOS you can also install it with Homebrew:

```bash
brew install --cask l0ng-ai/tap/openidea
```

## Sponsors

<table>
  <tr>
    <td width="180" align="center"><a href="https://openidea.hualong-ai.com/"><img src=".github/assets/hualong.png" alt="HuaLongAI" width="150"></a></td>
    <td>Thanks to <strong>HuaLongAI</strong> for sponsoring this project!<br>HuaLongAI is a stable, efficient API relay service for Codex, DeepSeek and Claude models, with 100% direct access to official sources, undiluted models and an average SLA above 99.2%. It offers transparent, token-level billing you can verify line by line, plus enterprise contracts and invoices. <a href="https://openidea.hualong-ai.com/">Sign up through OpenIDEA to get $2 in free credit.</a></td>
  </tr>
</table>

## Benchmark

Opening [freqtrade](https://github.com/freqtrade/freqtrade) (Python, ~770 files)
with warm caches, median of 5 runs:

|                             | OpenIDEA          | IntelliJ IDEA 2026.2.3 |
| --------------------------- | ----------------- | ---------------------- |
| Window with the project     | **0.9 s**         | 3.1 s                  |
| Ready (CPU settled)         | **1.1 s**         | 13.2 s                 |
| Memory (USS, all processes) | **169 MB**        | 2011 MB                |
| CPU time until ready        | **2.4 s**         | 47.9 s                 |
| Idle CPU                    | **4 %** of a core | 7 % of a core          |
| Quit                        | **0.3 s**         | 5.9 s                  |

A release build of OpenIDEA from `main` and IDEA with default settings and plugins, on
Windows 11, 32-core AMD, 62 GB RAM.
IDEA analyses Python more deeply, so "ready" doesn't mean the same work on
both sides. Both are measured from the outside, the same way: see
[`perf/compare`](perf/compare) to run it on your machine and projects.

## Plugins

Plugins add actions, completion, quick fixes, tool windows, custom editors,
themes, file icons and languages. They run as sandboxed WebAssembly components;
themes, icon themes and languages need no code at all.

Install them from Settings › Plugins, or start your own with
`openidea-plugin new` — see [Writing OpenIDEA plugins](https://openidea.sh/en/plugins).
The plugin API is still a preview.

## Community

- [Discord](https://discord.gg/AsZqMgxZm) — questions, feedback and release news.
- QQ group (ID `959996167`) — scan to join:

  <img src=".github/assets/qq-group-qr.png" alt="OpenIDEA QQ group QR code" width="200">

- WeChat group — scan to join:

  <img src=".github/assets/wechat-group-7.png" alt="WeChat group QR code" width="200">

- Contributing: see [CONTRIBUTING.md](CONTRIBUTING.md) and the [contributor docs](https://openidea.sh/en/contribute/setup).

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
