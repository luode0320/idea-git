import { execFileSync } from "node:child_process";
import { lstatSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

// 裁剪清单与剥离计划的最终裁决一致：被裁模块在保留源码、配置与 CI 中必须零命中。
// ide-lsp、ide-ssh 与 ide-terminal 属保留 crate（最小支撑、SSH 传输与内置终端），不在裁剪清单内。
// ssh、terminal 两个前端 feature 与 ssh、term 两个命令域随恢复计划保留，同样不在裁剪清单内。
// 排除清单固定登记文档、门禁自身、同步产物 AGENTS.md 与三份项目记忆状态文件；README.md 只跳过改动日志历史行，其余正文仍扫描。
export const TRIMMED_CRATES = [
  "ide-agent",
  "ide-ai",
  "ide-analysis",
  "ide-android",
  "ide-build",
  "ide-coverage",
  "ide-dap",
  "ide-db",
  "ide-docker",
  "ide-extension",
  "ide-flutter",
  "ide-github",
  "ide-heap",
  "ide-http",
  "ide-index",
  "ide-jdwp",
  "ide-jvm-attach",
  "ide-jvm-inspect",
  "ide-language",
  "ide-mcp",
  "ide-notebook",
  "ide-p4",
  "ide-pair",
  "ide-plugin",
  "ide-profiler",
  "ide-run",
  "ide-scaffold",
  "ide-sdk",
  "ide-spell",
  "ide-streams",
  "ide-svn",
  "ide-syntax",
  "ide-tools",
  "ide-web",
] as const;
export const TRIMMED_FEATURES = [
  "agents",
  "analysis",
  "aspnet",
  "build",
  "build-tools",
  "code-insight",
  "color-preview",
  "coverage",
  "cucumber",
  "database",
  "debugger",
  "dependencies",
  "deployment",
  "django",
  "dotnet",
  "github",
  "graphql",
  "http-client",
  "jinja",
  "jni",
  "libraries",
  "logcat",
  "lsp-messages",
  "macros",
  "mcp",
  "mobile-pairing",
  "notebook",
  "perf",
  "plots",
  "plugins",
  "profiler",
  "pytest",
  "python-console",
  "python-packages",
  "rails",
  "remote-dev",
  "run",
  "run-anything",
  "scratch",
  "services",
  "templates",
  "thymeleaf",
  "todo",
  "tools",
  "unity",
  "web",
  "whats-new",
] as const;
export const TRIMMED_TOP_DIRS = ["wit", "sdk", "plugins", "mobile", "docs"] as const;
export const TRIMMED_COMMAND_DOMAINS = [
  "agent",
  "analysis",
  "build",
  "coverage",
  "db",
  "docker",
  "flutter",
  "github",
  "heap",
  "history",
  "http",
  "notebook",
  "run",
  "scaffold",
  "sdk",
  "spell",
  "svn",
  "syntax",
  "tools",
  "web",
] as const;
export const TRIMMED_SHELL_MODULES = [
  "src-tauri/src/remote_dev.rs",
  "src-tauri/src/remote_container.rs",
  "src-tauri/src/remote_wsl.rs",
  "src-tauri/src/mobile.rs",
] as const;
export const EXCLUDED_PREFIXES = ["doc/"] as const;
export const EXCLUDED_FILES = [
  "scripts/build/check-trim.ts",
  "scripts/build/check-trim.test.ts",
  "AGENTS.md",
  "PROJECT_CURRENT.md",
  "PROJECT_HISTORY.md",
  "PROJECT_MEMORY.md",
] as const;
export const README_CHANGELOG_LINE_RE =
  /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} (feat|fix|refactor|style|docs|test|chore|perf|build|ci|revert): \[[^\]]+\] .+$/;

export type TrimHit = { category: string; rule: string; file: string; line?: number };

// 转义反斜杠与正则元字符，名称均为固定清单。
function escapeRe(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function namesPattern(names: readonly string[]): string {
  return names.map(escapeRe).join("|");
}

const CRATE_RE = new RegExp(`(?<![A-Za-z0-9_-])(${namesPattern(TRIMMED_CRATES)})(?![A-Za-z0-9_-])`);
const FEATURE_RE = new RegExp(`(?:@/features/|features/)(${namesPattern(TRIMMED_FEATURES)})(?![A-Za-z0-9_-])`);

function isExcluded(file: string): boolean {
  if ((EXCLUDED_FILES as readonly string[]).includes(file)) return true;
  return EXCLUDED_PREFIXES.some((prefix) => file.startsWith(prefix));
}

function isTextFile(buffer: Buffer): boolean {
  return !buffer.subarray(0, 8192).includes(0);
}

// 扫描给定的仓库相对路径清单，返回按类别记录的全部命中。
export function checkTrim(root: string, files: string[]): TrimHit[] {
  const hits: TrimHit[] = [];
  const scoped = files.filter((file) => !isExcluded(file));

  for (const file of scoped) {
    for (const crate of TRIMMED_CRATES) {
      if (file.startsWith(`crates/${crate}/`)) hits.push({ category: "crate-dir", rule: crate, file });
    }
    for (const feature of TRIMMED_FEATURES) {
      if (file.startsWith(`src/features/${feature}/`)) hits.push({ category: "feature-dir", rule: feature, file });
    }
    for (const dir of TRIMMED_TOP_DIRS) {
      if (file.startsWith(`${dir}/`)) hits.push({ category: "top-dir", rule: dir, file });
    }
    for (const domain of TRIMMED_COMMAND_DOMAINS) {
      if (file === `crates/ide-host/src/ops/${domain}.rs` || file.startsWith(`crates/ide-host/src/ops/${domain}/`)) {
        hits.push({ category: "command-domain", rule: domain, file });
      }
    }
    for (const shell of TRIMMED_SHELL_MODULES) {
      if (file === shell) hits.push({ category: "shell-module", rule: shell, file });
    }
  }

  for (const file of scoped) {
    const full = resolve(root, file);
    const info = lstatSync(full);
    if (info.isDirectory() || (info.isSymbolicLink() && !statSync(full).isFile())) continue;
    const buffer = readFileSync(full);
    if (!isTextFile(buffer)) continue;
    const lines = buffer.toString("utf8").split(/\r?\n/);
    for (let index = 0; index < lines.length; index++) {
      const line = lines[index] ?? "";
      if (file === "README.md" && README_CHANGELOG_LINE_RE.test(line)) continue;
      const crate = line.match(CRATE_RE);
      if (crate?.[1]) hits.push({ category: "crate-name", rule: crate[1], file, line: index + 1 });
      const feature = line.match(FEATURE_RE);
      if (feature?.[1]) hits.push({ category: "feature-ref", rule: feature[1], file, line: index + 1 });
      if (file === "crates/ide-host/src/ops/mod.rs") {
        const mod = line.match(/^\s*(?:pub\s+)?mod\s+([a-z0-9_]+)\s*;/);
        if (mod?.[1] && (TRIMMED_COMMAND_DOMAINS as readonly string[]).includes(mod[1])) {
          hits.push({ category: "command-domain", rule: mod[1], file, line: index + 1 });
        }
      }
    }
  }
  return hits;
}

export function trackedFiles(root: string): string[] {
  const output = execFileSync("git", ["ls-files", "-z"], { cwd: root, maxBuffer: 256 * 1024 * 1024 });
  return output.toString("utf8").split("\0").filter(Boolean);
}

export function summarize(hits: TrimHit[]): string {
  const counts = new Map<string, number>();
  for (const hit of hits) counts.set(hit.category, (counts.get(hit.category) ?? 0) + 1);
  const summary = [...counts.entries()].map(([category, count]) => `${category}=${count}`).join(", ");
  const samples = hits.slice(0, 25).map((hit) => {
    const location = hit.line ? `${hit.file}:${hit.line}` : hit.file;
    return `  [${hit.category}] ${hit.rule} -> ${location}`;
  });
  const more = hits.length > samples.length ? `\n  ... 其余 ${hits.length - samples.length} 条省略` : "";
  return `裁剪残留检查：${hits.length} 条命中（${summary || "无"}）\n${samples.join("\n")}${more}`;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const root = resolve(process.argv[2] ?? ".");
  const hits = checkTrim(root, trackedFiles(root));
  if (hits.length) {
    console.error(summarize(hits));
    process.exitCode = 1;
  } else {
    console.log("裁剪残留检查通过：被裁 crate、feature、目录、命令域与壳模块零命中");
  }
}
