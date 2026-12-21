import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const listeners = new Map<string, () => void>();
const settingsSyncNow = vi.fn();
const settingsSyncHasLocalChanges = vi.fn();

vi.mock("@/platform/ipc", async (orig) => {
  const actual = await orig<typeof import("@/platform/ipc")>();
  return {
    ...actual,
    isTauri: () => true,
    onIdeEvent: (type: string, handler: () => void) => {
      listeners.set(type, handler);
      return () => listeners.delete(type);
    },
    commands: {
      ...actual.commands,
      settingsSyncNow,
      settingsSyncHasLocalChanges,
    },
  };
});

const { claimAutoSync, installAutoSync, syncedStorage, writeSyncedStorage } = await import("../settingsSync");
const { useProject } = await import("@/platform/project");

describe("Settings Sync storage", () => {
  it("splits IDE state by category and keeps project-scoped entries out", () => {
    expect(
      syncedStorage({
        "gitidea.liveTemplates.v1": "[]",
        "gitidea.fileTemplates.v1.project:/p": "{}",
        "gitidea.macros.v1": "{}",
        "gitidea.projectTree.options": "{}",
      }),
    ).toEqual({
      templates: { "gitidea.liveTemplates.v1": "[]" },
      macros: { "gitidea.macros.v1": "{}" },
      ui: { "gitidea.projectTree.options": "{}" },
    });
  });

  it("replaces only the changed categories and never writes other keys", () => {
    localStorage.clear();
    localStorage.setItem("gitidea.macros.v1", "old");
    localStorage.setItem("gitidea.postfix.v1", "mine");
    localStorage.setItem("gitidea.projectTree.options", "gone");
    const sent = syncedStorage();
    writeSyncedStorage(
      { ui: { "gitidea.vim.v1": "on", "gitidea.recentProjects": "x" }, macros: { "gitidea.macros.v1": "new" } },
      sent,
      localStorage,
    );
    expect(localStorage.getItem("gitidea.macros.v1")).toBe("new");
    expect(localStorage.getItem("gitidea.postfix.v1")).toBe("mine");
    expect(localStorage.getItem("gitidea.projectTree.options")).toBeNull();
    expect(localStorage.getItem("gitidea.vim.v1")).toBe("on");
    expect(localStorage.getItem("gitidea.recentProjects")).toBeNull();
  });

  it("keeps what changed here while the sync ran", () => {
    localStorage.clear();
    localStorage.setItem("gitidea.toolWindowLayouts.v1", "before");
    localStorage.setItem("gitidea.projectTree.options", "before");
    const sent = syncedStorage();
    localStorage.setItem("gitidea.toolWindowLayouts.v1", "edited during the sync");
    localStorage.setItem("gitidea.vim.v1", "added during the sync");
    writeSyncedStorage(
      { ui: { "gitidea.toolWindowLayouts.v1": "remote", "gitidea.vim.v1": "remote" } },
      sent,
      localStorage,
    );
    expect(localStorage.getItem("gitidea.toolWindowLayouts.v1")).toBe("edited during the sync");
    expect(localStorage.getItem("gitidea.vim.v1")).toBe("added during the sync");
    expect(localStorage.getItem("gitidea.projectTree.options")).toBeNull();
  });
});

describe("automatic Settings Sync", () => {
  it("runs once for windows that ask at about the same time", () => {
    localStorage.clear();
    expect(claimAutoSync(60_000, 1_000_000)).toBe(true);
    expect(claimAutoSync(60_000, 1_030_000)).toBe(false);
    expect(claimAutoSync(5_000, 1_036_000)).toBe(true);
    expect(claimAutoSync(5_000, 1_038_000)).toBe(false);
    // The clock went back: the stored time is ahead, and expired.
    expect(claimAutoSync(60_000, 900_000)).toBe(true);
  });

  const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
  const synced = {
    result: { needsChoice: false, overwritten: [], settingsChanged: false, storage: {} },
    settings: null,
  };
  let dispose = () => {};

  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
    settingsSyncNow.mockReset().mockImplementation(() => ok(synced));
    settingsSyncHasLocalChanges.mockReset().mockImplementation(() => ok(true));
    useProject.setState({
      settings: { settingsSync: { repository: "git@example.test:me/s.git", auto: true } } as never,
    });
  });
  afterEach(() => {
    dispose();
    vi.useRealTimers();
  });

  it("syncs once on startup and 30 seconds after the last change, without asking for credentials", async () => {
    dispose = installAutoSync();
    await vi.advanceTimersByTimeAsync(0);
    expect(settingsSyncNow).toHaveBeenCalledTimes(1);
    expect(settingsSyncNow.mock.calls[0]?.[2]).toBe(false);
    useProject.setState({});
    await vi.advanceTimersByTimeAsync(0);
    expect(settingsSyncNow).toHaveBeenCalledTimes(1);

    listeners.get("settingsChanged")!();
    await vi.advanceTimersByTimeAsync(20_000);
    listeners.get("settingsChanged")!();
    await vi.advanceTimersByTimeAsync(29_000);
    expect(settingsSyncNow).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1_000);
    expect(settingsSyncNow).toHaveBeenCalledTimes(2);
  });

  it("stays off the network when nothing that syncs changed", async () => {
    dispose = installAutoSync();
    await vi.advanceTimersByTimeAsync(0);
    settingsSyncHasLocalChanges.mockImplementation(() => ok(false));
    listeners.get("settingsChanged")!();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(settingsSyncHasLocalChanges).toHaveBeenCalledTimes(1);
    expect(settingsSyncNow).toHaveBeenCalledTimes(1);
  });

  it("gates a WebDAV auto sync on the server URL, not the git repository", async () => {
    useProject.setState({
      settings: {
        settingsSync: { backend: "webdav", repository: "git@example.test:me/s.git", webdavUrl: "  ", auto: true },
      } as never,
    });
    dispose = installAutoSync();
    await vi.advanceTimersByTimeAsync(0);
    expect(settingsSyncNow).not.toHaveBeenCalled();

    useProject.setState({
      settings: {
        settingsSync: { backend: "webdav", webdavUrl: "https://dav.example.test/dav/gitidea", auto: true },
      } as never,
    });
    listeners.get("settingsChanged")!();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(settingsSyncNow).toHaveBeenCalledTimes(1);
  });

  it("syncs again after a sync that was running when the settings changed", async () => {
    let finish = () => {};
    settingsSyncNow.mockImplementationOnce(
      () => new Promise((resolve) => (finish = () => resolve({ status: "ok", data: synced }))),
    );
    dispose = installAutoSync();
    await vi.advanceTimersByTimeAsync(0);
    listeners.get("settingsChanged")!();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(settingsSyncNow).toHaveBeenCalledTimes(1);
    finish();
    await vi.advanceTimersByTimeAsync(0);
    expect(settingsSyncNow).toHaveBeenCalledTimes(2);
  });
});
