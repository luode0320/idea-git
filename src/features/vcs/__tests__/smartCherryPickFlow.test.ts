import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Commit, ProjectInfo } from "@/bindings";
import { useProject } from "@/platform/project";
import { useVcsConsole } from "../ops";
import { useVcs } from "../store";
import { notifications, provideNotificationService, type NotificationService } from "@/workbench/contributions";

const mocks = vi.hoisted(() => ({
  vcsOperation: vi.fn(),
  cancelRequest: vi.fn(),
  review: vi.fn(),
  execute: vi.fn(),
  ask: vi.fn(),
  showError: vi.fn(),
}));

const ok = (data: unknown) => Promise.resolve({ status: "ok" as const, data });
const cancelled = () =>
  Promise.resolve({
    status: "error" as const,
    error: { kind: "cancelled" as const, message: "cancelled" },
  });

vi.mock("@tauri-apps/api/core", async (original) => ({
  ...(await original<typeof import("@tauri-apps/api/core")>()),
  Channel: class {
    constructor(public onmessage: (line: string) => void = () => {}) {}
  },
}));

vi.mock("@/platform/ipc", async (original) => {
  const real = await original<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => false,
    commands: {
      ...real.commands,
      vcsOperation: (repo: string | null, request: number, op: unknown, onOutput: unknown) =>
        mocks.vcsOperation(repo, request, op, onOutput),
      vcsBranches: () => ok([]),
      cancelRequest: (request: number) => {
        mocks.cancelRequest(request);
        return ok(null);
      },
    },
  };
});

vi.mock("@/platform/actions", async (original) => ({
  ...(await original<typeof import("@/platform/actions")>()),
  executeAction: mocks.execute,
}));
vi.mock("@/workbench/messages", () => ({ ask: mocks.ask, showError: mocks.showError }));
vi.mock("../LocalChangesReviewDialog", () => ({ reviewLocalChanges: mocks.review }));

import { cherryPick, revertCommits } from "../operations";
import type { RepoCommit } from "../multiRoot";

const commit = (repo: string, id: string, timeMs = 0): RepoCommit => ({
  id,
  shortId: id.slice(0, 8),
  parents: [],
  author: "A",
  email: "a@example.com",
  timeMs,
  summary: `Commit ${id.slice(0, 4)}`,
  message: `Commit ${id.slice(0, 4)}`,
  refs: [],
  repo,
});

const A = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C = "cccccccccccccccccccccccccccccccccccccccc";

const notify = vi.fn<NotificationService["notify"]>();
const expire = vi.fn();
const previousService = notifications();
const notices = () => notify.mock.calls.map(([notice]) => notice);
const successNotice = () =>
  notices().find((notice) => notice.key === "vcs.operation" && notice.level === "info" && !notice.sticky);
const progressNotice = () =>
  notices().find(
    (notice) => notice.key === "vcs.operation" && notice.actions?.some((action) => action.label === "Cancel"),
  );
const cancelProgress = () => {
  const progress = progressNotice();
  expect(progress).toBeDefined();
  progress!.actions!.find((action) => action.label === "Cancel")!.run();
};
const tick = () => new Promise((resolve) => setTimeout(resolve, 0));

beforeEach(() => {
  mocks.vcsOperation.mockReset();
  mocks.cancelRequest.mockReset();
  mocks.review.mockReset();
  mocks.execute.mockReset();
  mocks.ask.mockReset();
  mocks.showError.mockReset();
  notify.mockReset();
  expire.mockReset();
  provideNotificationService({ notify, expire });
  useProject.setState({ project: { root: "/p" } as ProjectInfo, settings: null });
  useVcs.setState({
    available: false,
    root: "/p",
    roots: ["/p/repo-a", "/p/repo-b", "/p/repo-c"],
    repo: "/p/repo-a",
    status: [],
    operations: {},
    heads: {},
    kinds: {},
    branch: null,
    branches: [],
    branchesLoaded: false,
    remoteBusy: null,
  });
  useVcsConsole.setState({ lines: [] });
});

afterEach(() => {
  provideNotificationService(previousService);
  useProject.setState({ project: null, settings: null });
  useVcs.setState({ remoteBusy: null, status: [], repo: "/p/repo-a" });
});

describe("smart cherry-pick flow", () => {
  it("asks before cherry-pick and retries with smart when confirmed", async () => {
    const older = commit("/p/repo-a", "1111111111111111111111111111111111111111", 1);
    const newer = commit("/p/repo-a", "2222222222222222222222222222222222222222", 2);
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ localChanges: { files: ["src/a.ts", "b.txt"], conflicts: ["src/a.ts"] } }))
      .mockResolvedValueOnce(ok({ emptyCherryPicks: 0, action: "skip" }));
    let busyWhileReviewing: string | null = null;
    mocks.review.mockImplementation(async () => {
      busyWhileReviewing = useVcs.getState().remoteBusy;
      expect(progressNotice()).toBeDefined();
      return {
        mode: "smart",
        files: [["/p/repo-a", ["src/a.ts", "b.txt"]]] as const,
      };
    });

    await cherryPick([newer as Commit, older as Commit]);

    expect(mocks.review).toHaveBeenCalledExactlyOnceWith("cherryPick", [["/p/repo-a", ["src/a.ts", "b.txt"]]], false, [
      ["/p/repo-a", ["src/a.ts"]],
    ]);
    expect(mocks.vcsOperation).toHaveBeenCalledTimes(2);
    const [repo1, request1, op1] = mocks.vcsOperation.mock.calls[0]!;
    const [repo2, request2, op2] = mocks.vcsOperation.mock.calls[1]!;
    expect(repo1).toBe("/p/repo-a");
    expect(repo2).toBe("/p/repo-a");
    expect(request1).toBe(request2);
    expect(op1).toEqual({
      op: "cherryPick",
      commits: [older.id, newer.id],
      recordOrigin: false,
    });
    expect("smart" in (op1 as object)).toBe(false);
    expect(op2).toEqual({
      op: "cherryPick",
      commits: [older.id, newer.id],
      recordOrigin: false,
      smart: true,
    });
    expect(busyWhileReviewing).toBe("Cherry-picking");
    expect(successNotice()?.title).toContain("Cherry-picked");
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
  });

  it("stops silently when the confirmation is dismissed (cancel, Escape or close returns null)", async () => {
    mocks.vcsOperation.mockResolvedValueOnce(ok({ localChanges: { files: ["a.txt"], conflicts: [] } }));
    mocks.review.mockResolvedValueOnce(null);

    await cherryPick([commit("/p/repo-a", A) as Commit]);

    expect(mocks.vcsOperation).toHaveBeenCalledTimes(1);
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
    expect(successNotice()).toBeUndefined();
    expect(expire).toHaveBeenCalledWith("vcs.operation");
    expect(useVcs.getState().remoteBusy).toBeNull();
  });

  it("asks again when a non-smart retry is blocked again, without switching to smart by itself", async () => {
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ localChanges: { files: ["a.txt"], conflicts: ["a.txt"] } }))
      .mockResolvedValueOnce(ok({ localChanges: { files: ["b.txt"], conflicts: [] } }));
    mocks.review
      .mockResolvedValueOnce({ mode: "normal", files: [["/p/repo-a", ["a.txt"]]] })
      .mockResolvedValueOnce(null);

    await cherryPick([commit("/p/repo-a", A) as Commit]);

    expect(mocks.vcsOperation).toHaveBeenCalledTimes(2);
    expect(mocks.vcsOperation.mock.calls.map(([, , op]) => (op as { smart?: boolean }).smart)).toEqual([
      undefined,
      undefined,
    ]);
    expect(mocks.review).toHaveBeenCalledTimes(2);
    expect(mocks.review).toHaveBeenNthCalledWith(2, "cherryPick", [["/p/repo-a", ["b.txt"]]], false, [
      ["/p/repo-a", []],
    ]);
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
    expect(successNotice()).toBeUndefined();
  });

  it("stops silently when the operation is cancelled while the confirmation is open", async () => {
    mocks.vcsOperation.mockResolvedValueOnce(ok({ localChanges: { files: ["a.txt"], conflicts: [] } }));
    mocks.review.mockImplementation(async () => {
      cancelProgress();
      return { mode: "smart", files: [["/p/repo-a", ["a.txt"]]] };
    });

    await cherryPick([commit("/p/repo-a", A) as Commit]);

    expect(mocks.vcsOperation).toHaveBeenCalledTimes(1);
    expect(mocks.cancelRequest).toHaveBeenCalledTimes(1);
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
    expect(successNotice()).toBeUndefined();
  });

  it("accumulates empty picks by action and posts a sticky warning per repository", async () => {
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ restoreConflicts: { files: ["a.txt"], emptyCherryPicks: 1, action: "skip" } }))
      .mockResolvedValueOnce(
        ok({ restoreConflicts: { files: ["b.txt"], emptyCherryPicks: 1, action: "createEmpty" } }),
      );

    await cherryPick([commit("/p/repo-a", A, 2) as Commit, commit("/p/repo-b", B, 1) as Commit]);

    expect(mocks.vcsOperation.mock.calls.map(([repo]) => repo)).toEqual(["/p/repo-a", "/p/repo-b"]);
    const warnings = notices().filter((notice) => notice.key?.startsWith("vcs.restoreConflicts:"));
    expect(warnings).toHaveLength(2);
    expect(warnings.map((notice) => notice.key)).toEqual([
      "vcs.restoreConflicts:/p/repo-a",
      "vcs.restoreConflicts:/p/repo-b",
    ]);
    for (const warning of warnings) {
      expect(warning).toMatchObject({
        group: "vcs",
        userInitiated: true,
        level: "warning",
        sticky: true,
        title: "Cherry-pick completed, but restoring local changes conflicted",
        actions: [{ label: "Resolve…" }],
      });
      expect(warning.body).toContain("Resolve the conflicts in these files yourself.");
    }
    expect(warnings[0]!.body).toContain("a.txt");
    expect(warnings[1]!.body).toContain("b.txt");
    expect(notices().some((notice) => notice.key === "vcs.conflicts")).toBe(false);
    const success = successNotice();
    expect(success?.title).toBe("Cherry-picked 1 commit");
    expect(success?.body).toBe("Skipped one empty commit\nCreated one empty commit");

    await warnings[0]!.actions![0]!.run();
    await tick();
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
    expect(mocks.execute).not.toHaveBeenCalled();
  });

  it("opens the conflict resolver for a repository whose restore conflict remains", async () => {
    mocks.vcsOperation.mockResolvedValueOnce(
      ok({ restoreConflicts: { files: ["a.txt"], emptyCherryPicks: 0, action: "skip" } }),
    );
    useVcs.setState({
      repo: "/p/repo-b",
      status: [{ path: "/p/repo-a/a.txt", relPath: "a.txt", staged: null, unstaged: "conflicted", renamedFrom: null }],
    });

    await cherryPick([commit("/p/repo-a", A) as Commit]);

    const warning = notices().find((notice) => notice.key === "vcs.restoreConflicts:/p/repo-a");
    await warning!.actions![0]!.run();
    await tick();
    expect(mocks.execute).toHaveBeenCalledExactlyOnceWith("vcs.resolveConflicts");
    expect(useVcs.getState().repo).toBe("/p/repo-a");
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
  });

  it("continues after a restore conflict and counts that repository as completed", async () => {
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ restoreConflicts: { files: ["a.txt"], emptyCherryPicks: 0, action: "skip" } }))
      .mockResolvedValueOnce(cancelled());

    await cherryPick([commit("/p/repo-a", A, 2) as Commit, commit("/p/repo-b", B, 1) as Commit]);

    expect(mocks.vcsOperation.mock.calls.map(([repo]) => repo)).toEqual(["/p/repo-a", "/p/repo-b"]);
    const cancelNotice = notices().find((notice) => notice.title === "Git operation cancelled");
    expect(cancelNotice?.body).toBe("Completed in repo-a.");
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
    expect(successNotice()).toBeUndefined();
  });

  it("follows the backend's second response when the workspace changed while the dialog was open", async () => {
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ localChanges: { files: ["a.txt"], conflicts: ["a.txt"] } }))
      .mockResolvedValueOnce(ok({ restoreConflicts: { files: ["a.txt"], emptyCherryPicks: 0, action: "skip" } }));
    mocks.review.mockResolvedValueOnce({ mode: "smart", files: [["/p/repo-a", ["a.txt"]]] });

    await cherryPick([commit("/p/repo-a", A) as Commit]);

    expect(mocks.vcsOperation).toHaveBeenCalledTimes(2);
    expect(mocks.review).toHaveBeenCalledTimes(1);
    const warning = notices().find((notice) => notice.key === "vcs.restoreConflicts:/p/repo-a");
    expect(warning?.level).toBe("warning");
    expect(successNotice()).toBeDefined();
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
  });

  it("logs each cherry-pick attempt once", async () => {
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ localChanges: { files: ["a.txt"], conflicts: [] } }))
      .mockResolvedValueOnce(ok({ emptyCherryPicks: 0, action: "skip" }));
    mocks.review.mockResolvedValueOnce({ mode: "smart", files: [["/p/repo-a", ["a.txt"]]] });

    await cherryPick([commit("/p/repo-a", "1111111111111111111111111111111111111111") as Commit]);

    const logged = useVcsConsole
      .getState()
      .lines.filter((line) => line.kind === "cmd")
      .map((line) => line.text);
    expect(logged).toEqual(["git cherry-pick 11111111", "git cherry-pick 11111111"]);
  });

  it("leaves revert as a single call without the confirmation", async () => {
    mocks.vcsOperation.mockResolvedValueOnce(ok(null));

    await revertCommits([commit("/p/repo-a", A) as Commit]);

    expect(mocks.vcsOperation).toHaveBeenCalledExactlyOnceWith(
      "/p/repo-a",
      expect.any(Number),
      { op: "revert", commits: [A] },
      expect.anything(),
    );
    expect(mocks.review).not.toHaveBeenCalled();
    expect(notices().some((notice) => notice.key?.startsWith("vcs.restoreConflicts:"))).toBe(false);
    expect(successNotice()?.title).toContain("Reverted");
  });

  it("processes repositories in order and confirms a blocked repository with the multi-repo flag", async () => {
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ emptyCherryPicks: 0, action: "skip" }))
      .mockResolvedValueOnce(ok({ localChanges: { files: ["b.txt"], conflicts: ["b.txt"] } }))
      .mockResolvedValueOnce(ok({ emptyCherryPicks: 0, action: "skip" }));
    mocks.review.mockResolvedValueOnce({ mode: "smart", files: [["/p/repo-b", ["b.txt"]]] });

    await cherryPick([commit("/p/repo-a", A, 2) as Commit, commit("/p/repo-b", B, 1) as Commit]);

    expect(mocks.vcsOperation.mock.calls.map(([repo, , op]) => [repo, (op as { smart?: boolean }).smart])).toEqual([
      ["/p/repo-a", undefined],
      ["/p/repo-b", undefined],
      ["/p/repo-b", true],
    ]);
    expect(mocks.review).toHaveBeenCalledExactlyOnceWith("cherryPick", [["/p/repo-b", ["b.txt"]]], true, [
      ["/p/repo-b", ["b.txt"]],
    ]);
  });

  it("stops with later repositories untouched when the confirmation is dismissed in a multi-repo operation", async () => {
    mocks.vcsOperation
      .mockResolvedValueOnce(ok({ emptyCherryPicks: 0, action: "skip" }))
      .mockResolvedValueOnce(ok({ localChanges: { files: ["b.txt"], conflicts: [] } }));
    mocks.review.mockResolvedValueOnce(null);

    await cherryPick([
      commit("/p/repo-a", A, 3) as Commit,
      commit("/p/repo-b", B, 2) as Commit,
      commit("/p/repo-c", C, 1) as Commit,
    ]);

    expect(mocks.vcsOperation.mock.calls.map(([repo]) => repo)).toEqual(["/p/repo-a", "/p/repo-b"]);
    expect(mocks.review).toHaveBeenCalledTimes(1);
    const cancelNotice = notices().find((notice) => notice.title === "Git operation cancelled");
    expect(cancelNotice?.body).toBe("Completed in repo-a.");
    expect(notices().some((notice) => notice.level === "error")).toBe(false);
    expect(successNotice()).toBeUndefined();
  });
});
