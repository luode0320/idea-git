import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { tx } from "@/platform/i18n";
import { provideNotificationService } from "@/workbench/contributions";

const mocks = vi.hoisted(() => ({
  restore: vi.fn(),
  saveAll: vi.fn(async () => {}),
  refreshNow: vi.fn(async () => {}),
  showConflictsDialog: vi.fn(),
  executeAction: vi.fn(),
}));

const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
const failed = (message: string) =>
  Promise.resolve({ status: "error" as const, error: { kind: "invalid" as const, message, data: null } });

vi.mock("@/platform/ipc", async (original) => {
  const real = await original<typeof import("@/platform/ipc")>();
  return {
    ...real,
    commands: {
      ...real.commands,
      vcsRestoreSavedChanges: (repo: string | null) => mocks.restore(repo),
    },
  };
});
vi.mock("@/platform/actions", async (original) => ({
  ...(await original<typeof import("@/platform/actions")>()),
  executeAction: mocks.executeAction,
}));
vi.mock("../ops", async (original) => ({
  ...(await original<typeof import("../ops")>()),
  saveAll: mocks.saveAll,
}));
vi.mock("../store", async (original) => ({
  ...(await original<typeof import("../store")>()),
  refreshNow: mocks.refreshNow,
}));
vi.mock("../conflictsUi", async (original) => ({
  ...(await original<typeof import("../conflictsUi")>()),
  showConflictsDialog: mocks.showConflictsDialog,
}));

import { installSavedChangesNotice } from "../index";
import { restoreSavedChanges, savedChangesBody } from "../savedChanges";
import { useVcs } from "../store";

const initial = useVcs.getState();

function notificationsMock() {
  const notify = vi.fn<Parameters<typeof provideNotificationService>[0]["notify"]>();
  const expire = vi.fn<(key: string) => void>();
  provideNotificationService({ notify, expire });
  return { notify, expire };
}

beforeEach(() => {
  mocks.restore.mockReset();
  mocks.saveAll.mockReset().mockResolvedValue(undefined);
  mocks.refreshNow.mockReset().mockResolvedValue(undefined);
  mocks.showConflictsDialog.mockReset();
  mocks.executeAction.mockReset();
});

afterEach(() => {
  useVcs.setState(initial, true);
  provideNotificationService({ notify: () => undefined, expire: () => undefined });
});

describe("savedChangesBody", () => {
  it("describes cherry-pick saves separately from other operations", () => {
    expect(savedChangesBody("cherryPick")).toBe(
      tx("Your local changes were saved before cherry-picking and have not been restored yet."),
    );
    expect(savedChangesBody("checkout")).toBe(
      tx("Your local changes were saved before a Git operation and have not been restored yet."),
    );
  });
});

describe("installSavedChangesNotice", () => {
  it("notifies once per repository and expires after the changes are restored", () => {
    const { notify, expire } = notificationsMock();
    useVcs.setState({ root: "/ws", roots: ["/ws"], savedChanges: {} });
    const dispose = installSavedChangesNotice();
    try {
      useVcs.setState({ savedChanges: { "/ws": { reason: "cherryPick" } } });
      expect(notify).toHaveBeenCalledOnce();
      const notification = notify.mock.calls[0]![0];
      expect(notification).toMatchObject({
        group: "vcs",
        level: "warning",
        key: "vcs.savedChanges:/ws",
        sticky: true,
        title: tx("Local changes are still saved"),
        body: savedChangesBody("cherryPick"),
      });
      expect(notification.actions?.[0]?.label).toBe(tx("Restore Local Changes"));
      notification.actions?.[0]?.run();
      expect(mocks.executeAction).toHaveBeenCalledWith("vcs.restoreSavedChanges", { repo: "/ws" });

      // 同一仓库再次出现保存改动不重复提示。
      useVcs.setState({ savedChanges: { "/ws": { reason: "cherryPick" } } });
      expect(notify).toHaveBeenCalledOnce();

      useVcs.setState({ savedChanges: {} });
      expect(expire).toHaveBeenCalledWith("vcs.savedChanges:/ws");
    } finally {
      dispose();
    }
  });

  it("names the repository when the project has more than one", () => {
    const { notify } = notificationsMock();
    useVcs.setState({ root: "/ws", roots: ["/ws", "/ws/other"], savedChanges: {} });
    const dispose = installSavedChangesNotice();
    try {
      useVcs.setState({ savedChanges: { "/ws/other": { reason: "checkout" } } });
      expect(notify.mock.calls[0]![0]).toMatchObject({
        key: "vcs.savedChanges:/ws/other",
        title: "Local changes of other are still saved",
        body: savedChangesBody("checkout"),
      });
    } finally {
      dispose();
    }
  });
});

describe("restoreSavedChanges", () => {
  it("reports restored local changes", async () => {
    const { notify } = notificationsMock();
    useVcs.setState({ root: "/ws/repo", roots: ["/ws/repo"], savedChanges: {} });
    mocks.restore.mockReturnValueOnce(ok(true));
    await restoreSavedChanges("/ws/repo");
    expect(mocks.saveAll).toHaveBeenCalledOnce();
    expect(mocks.restore).toHaveBeenCalledWith("/ws/repo");
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ level: "info", title: tx("Local changes restored") }),
    );
  });

  it("tells the user when nothing was saved", async () => {
    const { notify } = notificationsMock();
    useVcs.setState({ root: "/ws/repo", roots: ["/ws/repo"], savedChanges: {} });
    mocks.restore.mockReturnValueOnce(ok(false));
    await restoreSavedChanges();
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ level: "info", title: tx("No saved local changes to restore") }),
    );
  });

  it("offers the conflicts dialog when restoring stopped on conflicts", async () => {
    const { notify } = notificationsMock();
    useVcs.setState({ root: "/ws/repo", roots: ["/ws/repo"], savedChanges: {} });
    const message = "local changes were restored with conflicts; resolve them (a copy stays in the stash)";
    mocks.restore.mockReturnValueOnce(failed(message));
    await restoreSavedChanges("/ws/repo");
    expect(mocks.refreshNow).toHaveBeenCalled();
    const notification = notify.mock.calls.find(([n]) => n.level === "error")![0];
    expect(notification.title).toBe(tx("Could not restore local changes"));
    expect(notification.body).toBe(tx(message));
    expect(notification.actions?.[0]?.label).toBe(tx("Resolve Conflicts…"));
    notification.actions?.[0]?.run();
    expect(mocks.showConflictsDialog).toHaveBeenCalledWith({ mergeRepo: "/ws/repo" });
  });

  it("explains why an unfinished operation blocks restoring", async () => {
    const { notify } = notificationsMock();
    useVcs.setState({ root: "/ws/repo", roots: ["/ws/repo"], savedChanges: {} });
    const message =
      "Finish or abort the Git operation in progress first. Saved local changes are restored automatically when it ends.";
    mocks.restore.mockReturnValueOnce(failed(message));
    await restoreSavedChanges("/ws/repo");
    const notification = notify.mock.calls.find(([n]) => n.level === "error")![0];
    expect(notification.body).toBe(tx(message));
    expect(notification.actions).toEqual([]);
  });

  it("reports nothing to restore without a repository", async () => {
    const { notify } = notificationsMock();
    useVcs.setState({ root: null, repo: null, roots: [], savedChanges: {} });
    await restoreSavedChanges();
    expect(mocks.restore).not.toHaveBeenCalled();
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ level: "info", title: tx("No saved local changes to restore") }),
    );
  });
});
