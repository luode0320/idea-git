// @vitest-environment node
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { expect, it } from "vitest";
import { checkTrim, TRIMMED_CRATES, TRIMMED_FEATURES } from "./check-trim.ts";

function fixture(files: Record<string, string>): { root: string; paths: string[] } {
  const root = mkdtempSync(join(tmpdir(), "openidea-trim-"));
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  }
  return { root, paths: Object.keys(files) };
}

it("裁剪清单数量与剥离计划一致", () => {
  expect(TRIMMED_CRATES).toHaveLength(40);
  expect(TRIMMED_FEATURES).toHaveLength(50);
});

it("保留文件零命中时通过", () => {
  const { root, paths } = fixture({
    "crates/ide-vcs/src/lib.rs": "pub fn stage() {}\n",
    "src/features/vcs/index.ts": "export {};\n",
    "src/features/index.ts": 'import "./vcs";\n',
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
    "src-tauri/src/remote_dev.rs": "pub fn start() {}\n",
    "wit/plugin.wit": "package demo;\n",
    "doc/plan.md": "计划提到 ide-svn 与 GitHub\n",
    "scripts/check-trim.ts": "ide-svn\n",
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
        "shell-module:src-tauri/src/remote_dev.rs",
        "top-dir:wit",
      ]),
    );
    expect(hits.filter((hit) => hit.file === "doc/plan.md")).toEqual([]);
    expect(hits.filter((hit) => hit.file === "scripts/check-trim.ts")).toEqual([]);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
