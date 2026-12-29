import { beforeEach, describe, expect, it, vi } from "vitest";

const openProject = vi.fn();
const openPaired = vi.fn();
const openWindow = vi.fn();
const openRemoteProject = vi.fn();
const connectRemote = vi.fn();

vi.mock("@/platform/remote", async (orig) => ({
  ...(await orig<typeof import("@/platform/remote")>()),
  connectRemote: (...a: unknown[]) => connectRemote(...a),
}));
vi.mock("@/workbench/projectWindow", () => ({
  openRemoteProject: (...a: unknown[]) => openRemoteProject(...a),
}));

vi.mock("@/platform/ipc", async (orig) => {
  const real = await orig<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => true,
    commands: {
      ...real.commands,
      closeProject: vi.fn(async () => {}),
      openProject: (path: string) => openPaired(path),
      windowOpenProject: (...args: unknown[]) => openWindow(...args),
    },
  };
});
vi.mock("@/platform/project", async (orig) => {
  const real = await orig<typeof import("@/platform/project")>();
  return { ...real, openProject: (p: string) => openProject(p) };
});
const executeAction = vi.fn(async (_id: string, _arg?: unknown) => true);
vi.mock("@/platform/actions", async (orig) => {
  const real = await orig<typeof import("@/platform/actions")>();
  return {
    ...real,
    // The app feature is not loaded here: stand in for its Open Recent action.
    getAction: (id: string) =>
      id === "file.openRecentProject" ? (real.getAction("file.openRecentProject") ?? {}) : real.getAction(id),
    executeAction: (id: string, arg?: unknown) =>
      id === "file.openRecentProject" ? executeAction(id, arg) : real.executeAction(id, arg),
  };
});

const { openRecent, useRecent } = await import("./recent");
const { useProject } = await import("@/platform/project");

beforeEach(() => {
  openProject.mockReset();
  openWindow.mockReset().mockResolvedValue({ status: "ok", data: { kind: "current" } });
  openRemoteProject.mockReset().mockResolvedValue(true);
  connectRemote.mockReset().mockResolvedValue(undefined);
  executeAction.mockClear();
  useRecent.setState({ opening: null });
  useProject.setState({ project: null, lightEdit: false });
});

describe("openRecent", () => {
  it("switches the phone to a paired SSH project and remembers its full location", async () => {
    vi.stubEnv("VITE_GITIDEA_PHONE", "1");
    const path = "ssh://box/srv/app";
    const project = { name: "app", root: "/srv/app", settings: {}, trusted: true, isGit: true };
    openPaired.mockResolvedValue({ status: "ok", data: project });
    try {
      expect(await openRecent({ path, name: "app" })).toBe(true);
      expect(openPaired).toHaveBeenCalledWith(path);
      expect(useProject.getState().project).toEqual(project);
      expect(sessionStorage.getItem("gitidea.phone.project")).toBe(path);
    } finally {
      sessionStorage.removeItem("gitidea.phone.project");
      vi.unstubAllEnvs();
    }
  });

  it("opens a saved SSH host directly even when the same recent was opened through the desktop", async () => {
    const { registerPhoneHostOpener } = await import("@/phone/project");
    vi.stubEnv("VITE_GITIDEA_PHONE", "1");
    const open = vi.fn(async () => true);
    const unregister = registerPhoneHostOpener(["box"], open);
    const path = "ssh://box/srv/app";
    sessionStorage.setItem("gitidea.phone.project", path);
    openPaired.mockClear();
    try {
      expect(await openRecent({ path, name: "app" })).toBe(true);
      expect(open).toHaveBeenCalledWith("box", "/srv/app");
      expect(openPaired).not.toHaveBeenCalled();
    } finally {
      unregister();
      sessionStorage.removeItem("gitidea.phone.project");
      vi.unstubAllEnvs();
    }
  });

  it("opens an SSH remote recent on its host and connects here when chosen", async () => {
    openRemoteProject.mockImplementationOnce(async (_target, _path, here) => {
      await (here as () => Promise<void>)();
      return true;
    });
    expect(await openRecent({ path: "ssh://box/srv/app", name: "app" })).toBe(true);
    expect(openRemoteProject).toHaveBeenCalledWith(
      { kind: "ssh", config: "box" },
      "/srv/app",
      expect.any(Function),
      null,
    );
    expect(connectRemote).toHaveBeenCalledWith({ kind: "ssh", config: "box" }, "/srv/app");
    expect(useRecent.getState().opening).toBeNull();
    expect(openProject).not.toHaveBeenCalled();
  });

  it("opens an SSH remote recent in the window chosen with a modifier key", async () => {
    expect(await openRecent({ path: "ssh://box/srv/app", name: "app" }, "new")).toBe(true);
    expect(openRemoteProject).toHaveBeenCalledWith(
      { kind: "ssh", config: "box" },
      "/srv/app",
      expect.any(Function),
      "new",
    );
  });

  it("joins an SSH remote open that is still connecting instead of connecting twice", async () => {
    let finish!: (ok: boolean) => void;
    openRemoteProject.mockReturnValue(new Promise<boolean>((resolve) => (finish = resolve)));
    const first = openRecent({ path: "ssh://box/srv/app", name: "app" });
    const second = openRecent({ path: "ssh://box/srv/app", name: "app" });
    finish(true);
    expect(await Promise.all([first, second])).toEqual([true, true]);
    expect(openRemoteProject).toHaveBeenCalledTimes(1);
    await openRecent({ path: "ssh://box/srv/app", name: "app" });
    expect(openRemoteProject).toHaveBeenCalledTimes(2);
  });

  it("still opens a plain local recent locally", async () => {
    await openRecent({ path: "/p/local", name: "local" });
    expect(openProject).toHaveBeenCalledWith("/p/local");
  });

  it("focuses an already-open local recent from LightEdit", async () => {
    useProject.setState({ lightEdit: true });
    openWindow.mockResolvedValue({ status: "ok", data: { kind: "focused", label: "project-1" } });
    expect(await openRecent({ path: "/p/local", name: "local" })).toBe(true);
    expect(openWindow).toHaveBeenCalledWith("/p/local", false, [], false);
    expect(openProject).not.toHaveBeenCalled();
    expect(useProject.getState().lightEdit).toBe(true);
  });

  it("hands the window chosen with a modifier key to the Open Recent action, project open or not", async () => {
    const local = { path: "/p/local", name: "local" };
    useProject.setState({
      project: { root: "/p/other", name: "other", trusted: true, isGit: false, settings: {} },
    });
    expect(await openRecent(local, "new")).toBe(true);
    expect(executeAction).toHaveBeenLastCalledWith("file.openRecentProject", { path: "/p/local", window: "new" });
    useProject.setState({ project: null, lightEdit: false });
    expect(await openRecent(local, "same")).toBe(true);
    expect(executeAction).toHaveBeenLastCalledWith("file.openRecentProject", { path: "/p/local", window: "same" });
    expect(openProject).not.toHaveBeenCalled();
    // A plain click from a window without a project still opens the project here.
    await openRecent(local);
    expect(openProject).toHaveBeenCalledWith("/p/local");
    expect(executeAction).toHaveBeenCalledTimes(2);
  });
});
