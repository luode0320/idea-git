import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const commit = vi.hoisted(() => vi.fn());
const createPatch = vi.hoisted(() => vi.fn());
const diffText = vi.hoisted(() => vi.fn());

vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  const ok = (data: unknown) => Promise.resolve({ status: "ok" as const, data });
  return {
    ...real,
    isTauri: () => false,
    call: async (p: Promise<{ status: "ok"; data: unknown }>) => (await p).data,
    commands: {
      ...real.commands,
      vcsCommit: commit.mockImplementation(() => ok("commit1")),
      vcsConfigGet: () => ok("configured"),
      vcsPendingPatch: createPatch.mockImplementation(() => ok("diff --git a/p b/p\n")),
      vcsDiffText: diffText.mockImplementation((path: string) => ok(`diff --git a${path} b${path}\n`)),
    },
  };
});

import type { CommitSelection, FileStatus } from "@/bindings";
import { useProject } from "@/platform/project";
import { deferred } from "@/test/deferred";
import { registerCommitCheckProvider } from "@/workbench/contributions";
import { useTasks } from "@/workbench/tasks";
import { checkCommitChanges, commitChanges } from "../changeOps";
import { registerCommitCheck } from "../commitCheckRegistry";
import { installDraftRevision } from "../commitSelection";
import { useCommit } from "../commitStore";
import { useVcs } from "../store";

const files: FileStatus[] = ["a", "b"].map((n) => ({
  path: `/p/${n}.ts`,
  relPath: `${n}.ts`,
  staged: null,
  unstaged: "modified",
  renamedFrom: null,
}));

let disposers: Array<() => void> = [];

beforeEach(() => {
  localStorage.clear();
  useProject.setState({ settings: null });
  commit.mockClear();
  createPatch.mockClear();
  useVcs.setState({
    available: false,
    root: "/p",
    repo: "/p",
    roots: ["/p"],
    status: files,
    branch: null,
    operations: {},
    heads: {},
  });
  useCommit.setState({
    message: "feat: x",
    amend: false,
    groupByRepo: true,
    excludedStagedRepos: new Set(),
    checks: new Map([["/p/b.ts", "none" as const]]),
    excludedHunks: new Map(),
    checkResult: null,
  });
  disposers = [installDraftRevision()];
});

afterEach(() => disposers.reverse().forEach((d) => d()));

describe("contributed before-commit checks", () => {
  it("stop the commit with their problems, and run on what it commits", async () => {
    const seen: Array<{ selection: CommitSelection; keys: string[] }> = [];
    disposers.push(
      registerCommitCheckProvider({
        checks: () => [{ key: "acme/markers", title: "Markers" }],
        run: async (selection, keys) => {
          seen.push({ selection, keys });
          return [{ title: "Markers", message: "Remove the marker.", path: "/p/a.ts", line: 3 }];
        },
      }),
    );
    expect(await commitChanges()).toBeUndefined();
    expect(commit).not.toHaveBeenCalled();
    expect(seen).toHaveLength(1);
    expect(seen[0]!.keys).toEqual(["acme/markers"]);
    expect(seen[0]!.selection.repositories[0]!.options.stage).toEqual(["/p/a.ts"]);
    const [problem] = useCommit.getState().checkResult!.problems;
    expect(problem).toMatchObject({ title: "Markers", text: "Remove the marker.", details: { label: "a.ts:4" } });

    // Commit Anyway: the shown problems are not asked again.
    expect(await commitChanges()).toEqual([{ repo: "/p", id: "commit1" }]);
    expect(seen).toHaveLength(1);
  });

  it("checks the included changes without committing and reruns previous failures", async () => {
    const checks = vi
      .fn()
      .mockResolvedValueOnce([{ title: "Markers", message: "Remove the marker." }])
      .mockResolvedValue([]);
    disposers.push(
      registerCommitCheckProvider({ checks: () => [{ key: "acme/markers", title: "Markers" }], run: checks }),
    );
    await checkCommitChanges();
    expect(useCommit.getState().checkResult).toMatchObject({ blocked: true });
    expect(checks.mock.calls[0]![0].repositories[0].options.stage).toEqual(["/p/a.ts"]);

    await checkCommitChanges();
    expect(checks).toHaveBeenCalledTimes(2);
    expect(useCommit.getState().checkResult).toEqual({ problems: [], blocked: false });
    expect(useCommit.getState().message).toBe("feat: x");
    expect(commit).not.toHaveBeenCalled();
  });

  it("runs checks again for a commit after a standalone warning", async () => {
    const check = vi.fn().mockReturnValueOnce({ severity: "warning", text: "Review this file." }).mockReturnValue(null);
    disposers.push(registerCommitCheck({ id: "test.review", title: "Review", run: check }));
    await checkCommitChanges();
    expect(useCommit.getState().checkResult).toMatchObject({ blocked: false, problems: [{ title: "Review" }] });

    expect(await commitChanges()).toEqual([{ repo: "/p", id: "commit1" }]);
    expect(check).toHaveBeenCalledTimes(2);
  });

  it("keeps previous issues available for review but rechecks after the included file changes", async () => {
    const check = vi.fn().mockReturnValue({ severity: "error", text: "Review this file." });
    disposers.push(registerCommitCheck({ id: "test.review", title: "Review", run: check }));
    await checkCommitChanges();
    useCommit.setState({ checks: new Map([["/p/a.ts", "none"]]) });
    expect(useCommit.getState().checkResult).toMatchObject({ stale: true, problems: [{ title: "Review" }] });

    expect(await commitChanges()).toBeUndefined();
    expect(check.mock.calls.map(([ctx]) => ctx.existing)).toEqual([["/p/a.ts"], ["/p/b.ts"]]);
    expect(commit).not.toHaveBeenCalled();
  });

  it("rechecks when an included repository detaches at the same commit", () => {
    const worker = "/p/worker";
    const other = "/p/other";
    const onBranch = { head: "main", headCommit: "same-id" };
    const heads = { "/p": onBranch, [worker]: onBranch, [other]: onBranch };
    useVcs.setState({
      roots: ["/p", worker, other],
      heads,
      status: [files[0]!, { ...files[1]!, path: worker + "/b.ts" }],
    });
    useCommit.setState({ checkResult: { blocked: true, problems: [{ title: "Review", text: "Review first." }] } });

    useVcs.setState({ heads: { ...heads } });
    useVcs.setState({ heads: { ...heads, [other]: { ...onBranch, head: null } } });
    expect(useCommit.getState().checkResult?.stale).toBeUndefined();

    useVcs.setState({ heads: { ...heads, [worker]: { ...onBranch, head: null } } });
    expect(useCommit.getState().checkResult?.stale).toBe(true);
  });

  it("discards feedback for an in-flight check when the draft changes and guards concurrent commits", async () => {
    const result = deferred<{ severity: "error"; text: string }>();
    const check = vi.fn(() => result.promise);
    disposers.push(registerCommitCheck({ id: "test.review", title: "Review", run: check }));
    const pending = checkCommitChanges();
    await vi.waitFor(() => expect(check).toHaveBeenCalledOnce());
    expect(await commitChanges()).toBeUndefined();
    useCommit.setState({ checks: new Map([["/p/a.ts", "none"]]) });
    result.resolve({ severity: "error", text: "Old result." });
    await pending;
    expect(useCommit.getState().checkResult).toBeNull();
    expect(useCommit.getState().operation).toBeNull();
    expect(commit).not.toHaveBeenCalled();
  });

  it("shows Committing… in the status bar until the commit finishes", async () => {
    const written = deferred<{ status: "ok"; data: string }>();
    commit.mockImplementationOnce(() => written.promise);
    const committing = () => useTasks.getState().tasks.find((t) => t.title === "Committing…");
    const pending = commitChanges();
    await vi.waitFor(() => expect(committing()).toMatchObject({ done: false }), { timeout: 2000 });
    written.resolve({ status: "ok", data: "commit1" });
    expect(await pending).toEqual([{ repo: "/p", id: "commit1" }]);
    expect(committing()?.done ?? true).toBe(true);
  });
});
