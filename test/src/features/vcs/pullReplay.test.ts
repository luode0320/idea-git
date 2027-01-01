import { beforeEach, describe, expect, it, vi } from "vitest";

const m = vi.hoisted(() => ({
  plan: vi.fn(),
  snapshot: vi.fn(),
  start: vi.fn(),
  abort: vi.fn(),
  proceed: vi.fn(),
  recover: vi.fn(),
  state: vi.fn(),
  execute: vi.fn(),
  refresh: vi.fn(),
  ask: vi.fn(),
  notify: vi.fn(),
  saveAll: vi.fn(),
  saveAllCalls: 0,
  supports: vi.fn(() => true),
  busy: null as string | null,
  project: { root: "/p" },
  listeners: new Set<(state: { remoteBusy: string | null }) => void>(),
}));
vi.mock("@tauri-apps/api/core", () => ({ Channel: class {} }));
vi.mock("@/platform/ipc", () => ({
  call: (value: unknown) => value,
  nextRequestId: () => 42,
  commands: {
    vcsProjectUpdatePlan: m.plan,
    vcsPullReplaySnapshot: m.snapshot,
    vcsPullReplayStart: m.start,
    vcsPullReplayAbort: m.abort,
    vcsPullReplayContinue: m.proceed,
    vcsPullReplayRecover: m.recover,
    vcsPullReplayState: m.state,
  },
}));
vi.mock("@/platform/i18n", () => ({
  tx: (text: string | TemplateStringsArray, ...values: unknown[]) =>
    typeof text === "string"
      ? text
      : text.reduce((out, part, index) => out + (index === 0 ? "" : String(values[index - 1])) + part, ""),
}));
vi.mock("@/platform/remote", () => ({ supportsRemoteCommand: m.supports }));
vi.mock("@/platform/project", () => ({ useProject: { getState: () => ({ project: m.project }) } }));
vi.mock("@/platform/actions", () => ({ executeAction: m.execute }));
vi.mock("@/workbench/contributions", () => ({ notifications: () => ({ notify: m.notify }) }));
vi.mock("@/workbench/messages", () => ({ ask: m.ask }));
vi.mock("@/features/vcs/ops", () => ({
  logConsole: vi.fn(),
  notify: m.notify,
  saveAll: m.saveAll,
  runGitOperationWith: async (
    _description: unknown,
    options: { onError?: (message: string) => boolean },
    fn: (context: unknown) => Promise<unknown>,
    alreadySaved = false,
  ) => {
    if (!alreadySaved) await m.saveAll();
    try {
      await fn({ request: 42, output: () => ({}) });
      return true;
    } catch (error) {
      await options.onError?.(String((error as Error).message));
      return false;
    }
  },
  runOp: async (_title: string, fn: () => Promise<unknown>, options?: { onError?: (message: string) => boolean }) => {
    try {
      return await fn();
    } catch (error) {
      await options?.onError?.(String((error as Error).message));
      return undefined;
    }
  },
}));
vi.mock("@/features/vcs/store", () => ({
  refreshNow: m.refresh,
  useVcs: {
    getState: () => ({ remoteBusy: m.busy }),
    setState: (state: { remoteBusy: string | null }) => {
      m.busy = state.remoteBusy;
      for (const listener of m.listeners) listener(state);
    },
    subscribe: (listener: (state: { remoteBusy: string | null }) => void) => {
      m.listeners.add(listener);
      return () => m.listeners.delete(listener);
    },
  },
}));

import { controlPullReplay, startPullReplay } from "@/features/vcs/pullReplay";
import { useVcs } from "@/features/vcs/store";

const snapshot = {
  remote: "origin",
  merge: "refs/heads/main",
  trackingRef: "refs/remotes/origin/main",
  worktreeFingerprint: "hash",
  inspection: {
    branch: "main",
    upstreamTip: "abc",
    localCommits: [{ id: "1234567890123", subject: "work" }],
    blockers: [],
  },
};

describe("pull replay confirmation", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    m.supports.mockReturnValue(true);
    m.busy = null;
    m.project = { root: "/p" };
    m.listeners.clear();
    m.plan.mockResolvedValue([{ root: "/p", parent: null, detachedSubmodule: false }]);
    m.snapshot.mockResolvedValue(snapshot);
    m.start.mockResolvedValue({ kind: "completed" });
    m.state.mockResolvedValue(null);
    m.refresh.mockResolvedValue(undefined);
    m.saveAll.mockReset();
    m.saveAll.mockResolvedValue(undefined);
    m.ask.mockResolvedValue({ button: "cancel" });
  });
  it("stops before inspection when the remote host lacks replay support", async () => {
    m.supports.mockReturnValue(false);
    await startPullReplay("/p");
    expect(m.plan).not.toHaveBeenCalled();
    expect(m.start).not.toHaveBeenCalled();
    expect(m.notify).toHaveBeenCalledWith(
      expect.objectContaining({ title: expect.stringContaining("Upgrade the host") }),
    );
  });
  it("never starts when confirmation is cancelled", async () => {
    await startPullReplay("/p");
    expect(m.ask).toHaveBeenCalledOnce();
    expect(m.saveAll).not.toHaveBeenCalled();
    expect(m.start).not.toHaveBeenCalled();
  });
  it("explains the replay with readable branch and commit details", async () => {
    m.snapshot.mockResolvedValue({
      ...snapshot,
      inspection: {
        ...snapshot.inspection,
        upstream: "origin/main",
        ahead: 1,
        behind: 2,
        localTip: "1234567890123456789012345678901234567890",
      },
    });
    await startPullReplay("/p");
    const body = m.ask.mock.calls[0]![0].body as string;
    expect(body).toContain("Replay first temporarily saves the current branch's unpushed commits");
    expect(body).toContain("then re-applies those saved commits on top one by one");
    expect(body).toContain("Branch: main → origin/main");
    expect(body).toContain("Remote new commits: 2");
    expect(body).toContain("Local commits to replay: 1");
    expect(body).toContain("work (12345678)");
    expect(body).not.toContain("/p");
    expect(body).not.toContain("refs/heads/main");
    expect(body).not.toContain("refs/remotes/origin/main");
    expect(body).not.toContain("1234567890123456789012345678901234567890");
  });
  it("passes the exact confirmed snapshot to the dedicated command", async () => {
    m.ask.mockResolvedValue({ button: "ok" });
    await startPullReplay("/p", { remote: "origin", branch: "main" });
    expect(m.saveAll).toHaveBeenCalledWith({ strict: true });
    expect(m.saveAll.mock.invocationCallOrder[0]).toBeLessThan(m.start.mock.invocationCallOrder[0]!);
    expect(m.start).toHaveBeenCalledWith("/p", 42, snapshot, true, expect.anything());
  });
  it("stops without starting when editor saving fails", async () => {
    m.ask.mockResolvedValue({ button: "ok" });
    m.saveAll.mockRejectedValue(new Error("save failed"));
    await startPullReplay("/p");
    expect(m.start).not.toHaveBeenCalled();
  });
  it("stops and asks for reconfirmation when saving makes the snapshot stale", async () => {
    m.ask.mockResolvedValue({ button: "ok" });
    m.start.mockRejectedValue(new Error("pull replay snapshot changed; confirm again"));
    await startPullReplay("/p");
    expect(m.saveAll).toHaveBeenCalledOnce();
    expect(m.start).toHaveBeenCalledWith("/p", 42, snapshot, true, expect.anything());
    expect(m.notify).toHaveBeenCalledWith(
      expect.objectContaining({ title: "Pull replay snapshot changed; review and confirm again" }),
    );
    expect(m.snapshot).toHaveBeenCalledOnce();
  });
  it("rejects a branch switched after selection before confirmation or saving", async () => {
    m.snapshot.mockResolvedValue({ ...snapshot, inspection: { ...snapshot.inspection, branch: "other" } });
    await startPullReplay("/p", undefined, undefined, "main");
    expect(m.notify).toHaveBeenCalled();
    expect(m.ask).not.toHaveBeenCalled();
    expect(m.saveAll).not.toHaveBeenCalled();
    expect(m.start).not.toHaveBeenCalled();
  });
  it("does not save if confirmation for the selected branch is cancelled", async () => {
    await startPullReplay("/p", undefined, undefined, "main");
    expect(m.ask).toHaveBeenCalledOnce();
    expect(m.saveAll).not.toHaveBeenCalled();
    expect(m.start).not.toHaveBeenCalled();
  });
  it("rejects another remote or branch before confirmation", async () => {
    await startPullReplay("/p", { remote: "other", branch: "main" });
    expect(m.ask).not.toHaveBeenCalled();
    expect(m.start).not.toHaveBeenCalled();
  });
  it("blocks multi-repository plans", async () => {
    m.plan.mockResolvedValue([{ root: "/p" }, { root: "/p/sub" }]);
    await startPullReplay("/p");
    expect(m.snapshot).not.toHaveBeenCalled();
    expect(m.start).not.toHaveBeenCalled();
  });
  it("does not execute blocked snapshots even if confirmation returns ok", async () => {
    m.snapshot.mockResolvedValue({
      ...snapshot,
      inspection: { ...snapshot.inspection, blockers: [{ kind: "mergeCommit", commits: ["abc"] }] },
    });
    m.ask.mockResolvedValue({ button: "ok" });
    await startPullReplay("/p");
    expect(m.start).not.toHaveBeenCalled();
  });
  it("saves editor buffers before continuing a paused replay", async () => {
    m.proceed.mockResolvedValue({ kind: "completed" });
    await controlPullReplay("/p", "continue");
    expect(m.saveAll).toHaveBeenCalledOnce();
    expect(m.saveAll.mock.invocationCallOrder[0]).toBeLessThan(m.proceed.mock.invocationCallOrder[0]!);
  });
  it("does not save editor buffers before aborting a paused replay", async () => {
    m.ask.mockResolvedValue({ button: "abort" });
    await controlPullReplay("/p", "abort");
    expect(m.saveAll).not.toHaveBeenCalled();
    expect(m.abort).toHaveBeenCalledOnce();
  });
  it.each([
    ["submodulesPresent", "Pull replay does not support repositories containing submodules"],
    ["isSubmodule", "Pull replay does not support a repository that is a submodule"],
  ])("explains and blocks %s before saving or starting", async (kind, reason) => {
    const onConfirmed = vi.fn();
    m.snapshot.mockResolvedValue({ ...snapshot, inspection: { ...snapshot.inspection, blockers: [{ kind }] } });
    m.ask.mockResolvedValue({ button: "ok" });
    await startPullReplay("/p", undefined, onConfirmed);
    expect(m.ask).toHaveBeenCalledWith(
      expect.objectContaining({
        body: expect.stringContaining(reason),
        buttons: [{ id: "cancel", label: "Close" }],
      }),
    );
    expect(onConfirmed).not.toHaveBeenCalled();
    expect(m.saveAll).not.toHaveBeenCalled();
    expect(m.start).not.toHaveBeenCalled();
  });
  it("opens the correct repository on restore conflict during single-repository start", async () => {
    m.ask.mockResolvedValue({ button: "ok" });
    m.start.mockRejectedValue(new Error("restore conflict"));
    m.state.mockResolvedValue({ phase: "restoreConflicts" });
    await startPullReplay(null);
    expect(m.state).toHaveBeenCalledWith("/p");
    expect(m.refresh).toHaveBeenCalled();
    expect(m.execute).toHaveBeenCalledWith("vcs.resolveConflicts", { repositories: ["/p"] });
    expect(m.notify).toHaveBeenCalledWith(expect.objectContaining({ title: "Pull replay paused" }));
  });
  it("opens the correct repository when single-repository start pauses on conflicts", async () => {
    m.ask.mockResolvedValue({ button: "ok" });
    m.start.mockResolvedValue({ kind: "paused", conflicts: ["file.txt"] });
    await startPullReplay(null);
    expect(m.execute).toHaveBeenCalledWith("vcs.resolveConflicts", { repositories: ["/p"] });
    expect(m.notify).toHaveBeenCalledWith(expect.objectContaining({ title: "Pull replay paused" }));
  });
  it("opens the correct repository on restore conflict after continue", async () => {
    m.proceed.mockRejectedValue(new Error("restore conflict"));
    m.state.mockResolvedValue({ phase: "restoreConflicts" });
    await controlPullReplay("/p", "continue");
    expect(m.state).toHaveBeenCalledWith("/p");
    expect(m.execute).toHaveBeenCalledWith("vcs.resolveConflicts", { repositories: ["/p"] });
    expect(m.notify).toHaveBeenCalledWith(expect.objectContaining({ title: "Pull replay paused" }));
  });
  it("serializes non-cancellable recovery and releases the lock on failure", async () => {
    let reject!: (error: Error) => void;
    m.recover.mockImplementation(
      () =>
        new Promise((_resolve, fail) => {
          reject = fail;
        }),
    );
    const first = controlPullReplay("/p", "recover");
    expect(m.busy).toBe("Recovering pull replay");
    await controlPullReplay("/p", "recover");
    expect(m.recover).toHaveBeenCalledOnce();
    expect(m.notify).toHaveBeenCalledWith(expect.objectContaining({ title: "Another Git operation is in progress" }));
    reject(new Error("recovery failed"));
    await first;
    expect(m.busy).toBeNull();
  });
  it("releases the recovery lock when the same project's object is replaced", async () => {
    let release!: () => void;
    m.recover.mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          release = resolve;
        }),
    );
    const running = controlPullReplay("/p", "recover");
    m.project = { ...m.project };
    release();
    await running;
    expect(m.busy).toBeNull();
  });
  it("does not clear a new project's task lock when recovery finishes", async () => {
    let release!: () => void;
    m.recover.mockImplementation(
      () =>
        new Promise<void>((resolve) => {
          release = resolve;
        }),
    );
    const running = controlPullReplay("/p", "recover");
    m.project = { root: "/other" };
    useVcs.setState({ remoteBusy: null });
    useVcs.setState({ remoteBusy: "Recovering pull replay" });
    release();
    await running;
    expect(m.busy).toBe("Recovering pull replay");
  });
  it("requires another confirmation before discarding conflict edits", async () => {
    await controlPullReplay("/p", "abort");
    expect(m.abort).not.toHaveBeenCalled();
    m.ask.mockResolvedValue({ button: "abort" });
    await controlPullReplay("/p", "abort");
    expect(m.abort).toHaveBeenCalledWith("/p", 42, true, expect.anything());
  });
});
