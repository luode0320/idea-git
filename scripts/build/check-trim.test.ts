// @vitest-environment node
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { expect, it } from "vitest";
import { checkTrim, TRIMMED_CRATES, TRIMMED_FEATURES } from "./check-trim.ts";

function fixture(files: Record<string, string>): { root: string; paths: string[] } {
  const root = mkdtempSync(join(tmpdir(), "gitidea-trim-"));
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  }
  return { root, paths: Object.keys(files) };
}

it("裁剪清单数量与剥离计划一致", () => {
  expect(TRIMMED_CRATES).toHaveLength(34);
  expect(TRIMMED_FEATURES).toHaveLength(46);
});

it("保留文件零命中时通过", () => {
  const { root, paths } = fixture({
    "crates/ide-vcs/src/lib.rs": "pub fn stage() {}\n",
    "src/features/vcs/index.ts": "export {};\n",
    "src/features/index.ts": 'import "./vcs";\nimport "@/features/remote-dev";\n',
    "src/features/remote-dev/index.ts": "export {};\n",
    "src-tauri/src/remote_dev.rs": "pub fn start() {}\n",
    "src-tauri/src/remote_container.rs": "pub fn start() {}\n",
    "src-tauri/src/remote_wsl.rs": "pub fn start() {}\n",
  });
  try {
    expect(checkTrim(root, paths)).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

it("报告被裁目录、引用、顶层目录、命令域与壳模块", () => {
  const { root, paths } = fixture({
    "crates/ide-svn/src/lib.rs": "pub struct Svn;\n",
    "src/features/github/index.ts": "export {};\n",
    "src/features/index.ts": 'import "@/features/agents/state";\n',
    "crates/ide-host/src/ops/svn.rs": "pub fn diff() {}\n",
    "crates/ide-host/src/ops/mod.rs": "pub mod svn;\n",
    "Cargo.toml": 'ide-svn = { path = "crates/ide-svn" }\n',
    "src-tauri/src/mobile.rs": "pub fn start() {}\n",
    "wit/plugin.wit": "package demo;\n",
    "doc/plan.md": "计划提到 ide-svn 与 GitHub\n",
    "scripts/build/check-trim.ts": "ide-svn\n",
  });
  try {
    const hits = checkTrim(root, paths);
    const summary = hits.map((hit) => `${hit.category}:${hit.rule}`).sort();
    expect(summary).toEqual(
      expect.arrayContaining([
        "crate-dir:ide-svn",
        "crate-name:ide-svn",
        "feature-dir:github",
        "feature-ref:agents",
        "command-domain:svn",
        "shell-module:src-tauri/src/mobile.rs",
        "top-dir:wit",
      ]),
    );
    expect(hits.filter((hit) => hit.file === "doc/plan.md")).toEqual([]);
    expect(hits.filter((hit) => hit.file === "scripts/build/check-trim.ts")).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

it("排除 AGENTS.md 与 README 改动日志历史行，但扫描 README 其余内容", () => {
  const { root, paths } = fixture({
    "AGENTS.md": "ide-svn\n",
    "README.md":
      "标题 ide-svn\n2026-12-15 19:18:00 refactor: [裁剪波次二与 SVN 宿主域] 删除 ide-svn 与 ide-plugin\n正文 ide-plugin\n",
  });
  try {
    const hits = checkTrim(root, paths);
    expect(hits.map((hit) => `${hit.file}:${hit.line}`)).toEqual(["README.md:1", "README.md:3"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

it("排除三份项目记忆状态文件，但继续扫描其他根文件", () => {
  const { root, paths } = fixture({
    "PROJECT_CURRENT.md": "历史记录提到 src/features/github 与 ide-svn\n",
    "PROJECT_HISTORY.md": "历史记录提到 ide-svn\n",
    "PROJECT_MEMORY.md": "只读盘点提到 crates/ide-svn\n",
    "NOTICE.md": "ide-svn\n",
  });
  try {
    const hits = checkTrim(root, paths);
    expect(hits.map((hit) => hit.file)).toEqual(["NOTICE.md"]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
