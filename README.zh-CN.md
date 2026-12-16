<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src-tauri/icons/source/openidea-wordmark-dark.svg">
    <img src="src-tauri/icons/source/openidea-wordmark.svg" alt="OpenIDEA" height="56">
  </picture>
</p>

<p align="center">
  你熟悉的 IDE，用 Rust 重新打造。
</p>

<p align="center">
  <a href="README.md">English</a> · 简体中文 · <a href="README.tr.md">Türkçe</a> · <a href="README.ru.md">Русский</a>
</p>

<p align="center">
  <a href="https://github.com/luode0320/idea-git/releases/latest"><b>下载</b></a>
</p>

OpenIDEA 是一个以 Rust 为核心、沿用 IntelliJ IDEA 使用方式的桌面应用。本仓库是在上游 OpenIDEA
基础上剥离出的「仅 Git 工作流」版本：保留编辑器（含差异与合并视图）、项目树、搜索、设置、查看器与
IDEA 快捷键习惯，去掉 Git 工作流以外的全部功能——不含语言服务、调试器、终端、数据库、HTTP 工具、
插件与远程开发。

Git 是本版本的核心：状态与暂存、提交、日志与历史、分支、合并与变基、暂存架、拉取与推送。
提供 macOS、Windows 和 Linux 版本。

## 与上游的关系

本仓库是上游 OpenIDEA 的独立分支版本：仅保留 Git 工作流并剥离其余功能，由本仓库自行发布维护。
上游的赞助商与社区渠道（Discord、QQ 群、微信群）不适用于本仓库；问题反馈与版本发布请走
[本仓库 GitHub Issues](https://github.com/luode0320/idea-git/issues) 与
[Releases 页面](https://github.com/luode0320/idea-git/releases)。

- 参与贡献：参见 [AGENTS.md](AGENTS.md)。

## 许可证

[Apache 2.0](LICENSE)。随附的第三方资源列在 [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) 中。

<sub>与 JetBrains 无关联。IntelliJ IDEA 是 JetBrains s.r.o. 的商标。</sub>
