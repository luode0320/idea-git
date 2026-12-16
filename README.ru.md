<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="src-tauri/icons/source/openidea-wordmark-dark.svg">
    <img src="src-tauri/icons/source/openidea-wordmark.svg" alt="OpenIDEA" height="56">
  </picture>
</p>

<p align="center">
  Знакомая вам IDE, переписанная на Rust.
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.tr.md">Türkçe</a> · Русский
</p>

<p align="center">
  <a href="https://github.com/luode0320/idea-git/releases/latest"><b>Скачать</b></a>
</p>

OpenIDEA — настольное приложение в стиле IntelliJ IDEA с ядром на Rust. Этот репозиторий —
выделенная из вышестоящего OpenIDEA версия только для работы с Git: сохранены редактор
(с представлениями различий и слияния), дерево проекта, поиск, настройки, просмотрщики и привычные
сочетания клавиш IDEA; всё вне Git-процесса убрано — нет языковых серверов, отладчика, терминала,
базы данных, HTTP-инструментов, плагинов и удалённой разработки.

В центре этой версии — Git: состояние и индексация, коммиты, журнал и история, ветки, слияние и
перебазирование, полка stash, pull и push. Сборки для macOS, Windows и Linux.

## Связь с вышестоящим проектом

Этот репозиторий — независимый форк вышестоящего проекта OpenIDEA, сокращённый до работы с Git и
выпускаемый в своём канале. Спонсорские и общественные каналы вышестоящего проекта (Discord,
группы QQ и WeChat) к этому репозиторию не относятся; для замечаний, обратной связи и релизов
используйте [GitHub Issues этого репозитория](https://github.com/luode0320/idea-git/issues) и
[страницу релизов](https://github.com/luode0320/idea-git/releases).

- Как внести вклад: см. [AGENTS.md](AGENTS.md).

## Лицензия

[Apache 2.0](LICENSE). Включённые в поставку сторонние ресурсы перечислены в [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md).

<sub>OpenIDEA не связан с JetBrains. IntelliJ IDEA — товарный знак JetBrains s.r.o.</sub>
