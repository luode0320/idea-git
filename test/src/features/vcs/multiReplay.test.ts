import { beforeEach, expect, it, vi } from "vitest";
const m = vi.hoisted(() => ({
  plan: vi.fn(),
  snapshot: vi.fn(),
  start: vi.fn(),
  state: vi.fn(),
  ask: vi.fn(),
  save: vi.fn(),
  notify: vi.fn(),
  execute: vi.fn(),
  refresh: vi.fn(),
  busy: false,
  runnerCount: 0,
  project: { root: "/project", name: "project" },
  session: null as { id: string } | null,
  projectListeners: new Set<() => void>(),
  remoteListeners: new Set<() => void>(),
  taskWait: null as Promise<void> | null,
  taskEntered: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ Channel: class {} }));
vi.mock("@/platform/ipc", () => ({
  call: (p: unknown) => p,
  isCancelled: (error: { kind?: string }) => error?.kind === "cancelled",
  nextRequestId: () => 1,
  commands: {
    vcsProjectUpdatePlan: m.plan,
    vcsPullReplaySnapshot: m.snapshot,
    vcsPullReplayStart: m.start,
    vcsPullReplayState: m.state,
  },
}));
vi.mock("@/platform/i18n", () => ({
  tx: (text: string | TemplateStringsArray, ...values: unknown[]) =>
    typeof text === "string"
      ? text
      : text.reduce((out, part, index) => out + (index === 0 ? "" : String(values[index - 1])) + part, ""),
}));
vi.mock("@/platform/remote", () => ({
  supportsRemoteCommand: () => true,
  projectLocation: (root: string | null | undefined) => (root ? `${m.session?.id ?? "local"}:${root}` : null),
  useRemote: {
    getState: () => ({ session: m.session }),
    subscribe: (listener: () => void) => {
      m.remoteListeners.add(listener);
      return () => m.remoteListeners.delete(listener);
    },
  },
}));
vi.mock("@/platform/project", () => ({
  useProject: {
    getState: () => ({ project: m.project }),
    subscribe: (listener: () => void) => {
      m.projectListeners.add(listener);
      return () => m.projectListeners.delete(listener);
    },
  },
}));
vi.mock("@/platform/actions", () => ({ executeAction: m.execute }));
vi.mock("@/workbench/contributions", () => ({ notifications: () => ({ notify: m.notify }) }));
vi.mock("@/workbench/messages", () => ({ ask: m.ask }));
vi.mock("@/features/vcs/ops", () => ({
  logConsole: vi.fn(),
  errorMessage: (error: Error) => error.message,
  saveAll: m.save,
  runGitOperationWith: async (
    _: unknown,
    opts: { onError?: (s: string) => boolean; reportPause?: (cancelled: boolean) => boolean },
    fn: (context: unknown) => Promise<unknown>,
    _alreadySaved: boolean,
    isCurrent: () => boolean,
  ) => {
    if (m.busy) return false;
    m.busy = true;
    m.runnerCount++;
    try {
      m.taskEntered();
      if (m.taskWait) await m.taskWait;
      if (!isCurrent()) return false;
      await fn({ request: 1, output: () => ({}), cancelled: () => false });
      opts.reportPause?.(false);
      return true;
    } catch (error) {
      if ((error as { kind?: string }).kind === "cancelled") opts.reportPause?.(true);
      else await opts.onError?.((error as Error).message);
      return false;
    } finally {
      m.busy = false;
    }
  },
  runOp: async (_: string, fn: () => Promise<unknown>, opts?: { onError?: (s: string) => boolean }) => {
    try {
      return await fn();
    } catch (e) {
      opts?.onError?.((e as Error).message);
      return undefined;
    }
  },
}));
vi.mock("@/features/vcs/store", () => ({ refreshNow: m.refresh }));
import { startPullReplayGroup } from "@/features/vcs/pullReplay";
const repos = ["/a", "/b", "/c"];
const snapshot = (repo: string) => ({
  remote: "origin",
  merge: "refs/heads/main",
  trackingRef: `refs/remotes/origin/${repo.slice(1)}`,
  worktreeFingerprint: repo,
  inspection: {
    branch: "main",
    localTip: "local",
    upstreamTip: "remote",
    ahead: 1,
    behind: 1,
    localCommits: [{ id: "123456789012", subject: `commit ${repo}` }],
    blockers: [],
  },
});
beforeEach(() => {
  vi.resetAllMocks();
  m.busy = false;
  m.runnerCount = 0;
  m.project = { root: "/project", name: "project" };
  m.session = null;
  m.projectListeners.clear();
  m.remoteListeners.clear();
  m.taskWait = null;
  m.plan.mockImplementation(async (roots: string[]) =>
    roots.map((root) => ({ root, parent: null, detachedSubmodule: false })),
  );
  m.snapshot.mockImplementation(async (repo: string) => snapshot(repo));
  m.ask.mockResolvedValue({ button: "cancel" });
  m.save.mockResolvedValue(undefined);
  m.start.mockResolvedValue({ kind: "completed" });
  m.state.mockResolvedValue(null);
  m.refresh.mockResolvedValue(undefined);
});
it("reports a project switch while waiting before execution without claiming cancellation", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  let release!: () => void;
  let entered!: () => void;
  const waiting = new Promise<void>((resolve) => {
    entered = resolve;
  });
  m.taskWait = new Promise<void>((resolve) => {
    release = resolve;
  });
  m.taskEntered.mockImplementation(entered);
  const running = startPullReplayGroup(repos);
  await waiting;
  m.project = { root: "/other", name: "other" };
  m.projectListeners.forEach((listener) => listener());
  release();
  await running;
  expect(m.start).not.toHaveBeenCalled();
  const report = m.notify.mock.calls.at(-1)![0].body;
  expect(report).toContain("Project changed; remaining repositories were not executed");
  expect(report).toContain("Not executed repositories: /a, /b, /c");
  expect(report).not.toContain("Pull replay cancelled");
});
it("continues remaining repositories when the same project is renamed", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/a") {
      m.project = { ...m.project, name: "renamed" };
      m.projectListeners.forEach((listener) => listener());
    }
    return { kind: "completed" };
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(repos);
  expect(m.notify).toHaveBeenCalledWith(expect.objectContaining({ title: "Pull replay completed" }));
});
it("keeps the confirmed flow when the project object changes during inspection", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.plan.mockImplementation(async (roots: string[]) => {
    m.project = { ...m.project, name: "renamed" };
    return roots.map((root) => ({ root, parent: null, detachedSubmodule: false }));
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(repos);
});
it("stops when a remote session is replaced at the same project location", async () => {
  m.session = { id: "host" };
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/a") m.session = { id: "host" };
    return { kind: "completed" };
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a"]);
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringContaining("Not executed repositories: /b, /c") }),
  );
});
it("stays stopped if the project switches away and back between repositories", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/a") {
      m.project = { root: "/other", name: "other" };
      m.projectListeners.forEach((listener) => listener());
      m.project = { root: "/project", name: "project" };
      m.projectListeners.forEach((listener) => listener());
    }
    return { kind: "completed" };
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a"]);
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringContaining("Not executed repositories: /b, /c") }),
  );
  expect(m.projectListeners.size).toBe(0);
  expect(m.remoteListeners.size).toBe(0);
});
it("stops remaining repositories when the project actually changes", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/a") m.project = { root: "/other", name: "other" };
    return { kind: "completed" };
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a"]);
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringContaining("Not executed repositories: /b, /c") }),
  );
});
it("holds one task lock while refreshing between repositories", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  let release!: () => void;
  let entered!: () => void;
  const waiting = new Promise<void>((resolve) => {
    entered = resolve;
  });
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  m.refresh.mockImplementationOnce(async () => {
    entered();
    await gate;
  });
  const running = startPullReplayGroup(repos);
  await waiting;
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a"]);
  expect(m.busy).toBe(true);
  expect(m.runnerCount).toBe(1);
  release();
  await running;
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(repos);
  expect(m.runnerCount).toBe(1);
  expect(m.busy).toBe(false);
});
it("reports cancellation without calling the error handler and leaves later repositories unexecuted", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/b") {
      throw Object.assign(new Error("cancelled"), { kind: "cancelled" });
    }
    return { kind: "completed" };
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a", "/b"]);
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({
      title: "Pull replay stopped",
      body: expect.stringContaining("Cancelled repository: /b — Pull replay cancelled"),
    }),
  );
  const report = m.notify.mock.calls.at(-1)![0].body;
  expect(report).toContain("Completed repositories: /a");
  expect(report).toContain("Not executed repositories: /c");
  expect(report).not.toContain("Failed repository:");
});
it("inspects every repository before one confirmation and cancellation writes nothing", async () => {
  const onConfirmed = vi.fn();
  await startPullReplayGroup(repos, onConfirmed);
  expect(m.snapshot.mock.calls.map(([repo]) => repo)).toEqual(repos);
  expect(m.ask).toHaveBeenCalledOnce();
  const body = m.ask.mock.calls[0]![0].body;
  expect(body.match(/Branch: main → origin\/main/g)).toHaveLength(3);
  for (const repo of repos) {
    expect(body).toContain(`Repository: ${repo}`);
    expect(body).toContain(`commit ${repo}`);
  }
  expect(body).not.toContain("refs/remotes/origin/");
  expect(m.save).not.toHaveBeenCalled();
  expect(onConfirmed).not.toHaveBeenCalled();
  expect(m.start).not.toHaveBeenCalled();
});
it("any blocker prevents saving or starting all repositories", async () => {
  m.snapshot.mockImplementation(async (repo: string) =>
    repo === "/b"
      ? { ...snapshot(repo), inspection: { ...snapshot(repo).inspection, blockers: [{ kind: "submodulesPresent" }] } }
      : snapshot(repo),
  );
  m.ask.mockResolvedValue({ button: "ok" });
  await startPullReplayGroup(repos);
  expect(m.snapshot).toHaveBeenCalledTimes(3);
  expect(m.ask.mock.calls[0]![0].body).toContain("Pull replay does not support repositories containing submodules");
  expect(m.save).not.toHaveBeenCalled();
  expect(m.start).not.toHaveBeenCalled();
});
it("blocks the complete plan when a detached child appears", async () => {
  m.plan.mockResolvedValue([
    ...repos.map((root) => ({ root, parent: null, detachedSubmodule: false })),
    { root: "/a/sub", parent: "/a", detachedSubmodule: true },
  ]);
  m.ask.mockResolvedValue({ button: "ok" });
  await startPullReplayGroup(repos);
  expect(m.snapshot).toHaveBeenCalledTimes(3);
  expect(m.ask.mock.calls[0]![0].body).toContain("/a/sub");
  expect(m.start).not.toHaveBeenCalled();
  expect(m.save).not.toHaveBeenCalled();
});
it("reports failed inspection without starting any repository", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.snapshot.mockImplementation(async (repo: string) => {
    if (repo === "/b") throw new Error("unavailable");
    return snapshot(repo);
  });
  await startPullReplayGroup(repos);
  expect(m.snapshot).toHaveBeenCalledTimes(3);
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({
      title: "Pull replay inspection failed",
      body: expect.stringContaining("/b: unavailable"),
    }),
  );
  expect(m.ask).toHaveBeenCalledWith(
    expect.objectContaining({
      body: expect.stringMatching(/\/a[\s\S]*commit \/a[\s\S]*\/b: unavailable[\s\S]*\/c[\s\S]*commit \/c/),
      buttons: [{ id: "cancel", label: "Close" }],
    }),
  );
  expect(m.save).not.toHaveBeenCalled();
  expect(m.start).not.toHaveBeenCalled();
});
it("rechecks every confirmed snapshot after saving and stops before the first start if a later one changed", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.snapshot.mockImplementation(async (repo: string) => {
    const current = snapshot(repo);
    return repo === "/c" && m.save.mock.calls.length ? { ...current, worktreeFingerprint: "changed" } : current;
  });
  await startPullReplayGroup(repos);
  expect(m.snapshot).toHaveBeenCalledTimes(6);
  expect(m.start).not.toHaveBeenCalled();
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({
      body: expect.stringMatching(/\/c[\s\S]*review and confirm again|review and confirm again[\s\S]*\/c/),
    }),
  );
});
it("reports a post-save inspection error and starts no repository", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.snapshot.mockImplementation(async (repo: string) => {
    if (repo === "/b" && m.save.mock.calls.length) throw new Error("cannot read repository");
    return snapshot(repo);
  });
  await startPullReplayGroup(repos);
  expect(m.start).not.toHaveBeenCalled();
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({
      title: "Pull replay inspection failed",
      body: expect.stringContaining("/b: cannot read repository"),
    }),
  );
});
it("does not mislabel an unreadable replay state as a restore conflict", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/b") throw new Error("start failed");
    return { kind: "completed" };
  });
  m.state.mockRejectedValue(new Error("state unavailable"));
  await startPullReplayGroup(repos);
  expect(m.execute).not.toHaveBeenCalled();
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringContaining("state unavailable") }),
  );
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a", "/b"]);
});
it("reports restore conflicts as paused and opens the affected repository", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/b") throw new Error("restore conflict");
    return { kind: "completed" };
  });
  m.state.mockResolvedValue({ phase: "restoreConflicts" });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a", "/b"]);
  expect(m.state).toHaveBeenCalledWith("/b");
  expect(m.execute).toHaveBeenCalledWith("vcs.resolveConflicts", { repositories: ["/b"] });
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringMatching(/\/a[\s\S]*Paused repository: \/b[\s\S]*\/c/) }),
  );
});
it("stops at a conflict and reports completed, paused and unexecuted repositories", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) =>
    repo === "/b" ? { kind: "paused", conflicts: ["file"], state: {} } : { kind: "completed" },
  );
  await startPullReplayGroup(repos);
  expect(m.save).toHaveBeenCalledTimes(1);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a", "/b"]);
  expect(m.execute).toHaveBeenCalledWith("vcs.resolveConflicts", { repositories: ["/b"] });
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringMatching(/\/a[\s\S]*\/b[\s\S]*\/c/) }),
  );
});
it("stops on cancellation without starting later repositories", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/b") throw new Error("cancelled");
    return { kind: "completed" };
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a", "/b"]);
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringMatching(/\/a[\s\S]*\/b[\s\S]*cancelled[\s\S]*\/c/) }),
  );
});
it("stops on stale snapshot and reports the remaining repositories", async () => {
  m.ask.mockResolvedValue({ button: "ok" });
  m.start.mockImplementation(async (repo: string) => {
    if (repo === "/b") throw new Error("pull replay snapshot changed; confirm again");
    return { kind: "completed" };
  });
  await startPullReplayGroup(repos);
  expect(m.start.mock.calls.map(([repo]) => repo)).toEqual(["/a", "/b"]);
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringMatching(/\/a[\s\S]*\/b[\s\S]*\/c/) }),
  );
  expect(m.notify).toHaveBeenCalledWith(
    expect.objectContaining({ body: expect.stringContaining("review and confirm again") }),
  );
});
