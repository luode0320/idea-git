import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
const m = vi.hoisted(() => ({ save: vi.fn(), ask: vi.fn(), start: vi.fn(), plan: vi.fn(), snapshot: vi.fn() }));
vi.mock("@tauri-apps/api/core", async (load) => ({
  ...(await load<typeof import("@tauri-apps/api/core")>()),
  Channel: class {},
}));
vi.mock("@/features/vcs/store", async (load) => ({
  ...(await load<typeof import("@/features/vcs/store")>()),
  refreshNow: vi.fn(),
}));
vi.mock("@/features/vcs/settingsUi", async (load) => ({
  ...(await load<typeof import("@/features/vcs/settingsUi")>()),
  saveVcsSetting: m.save,
}));
vi.mock("@/workbench/messages", async (load) => ({
  ...(await load<typeof import("@/workbench/messages")>()),
  ask: m.ask,
}));
vi.mock("@/platform/ipc", async (load) => {
  const real = await load<typeof import("@/platform/ipc")>();
  return {
    ...real,
    commands: {
      ...real.commands,
      vcsProjectUpdatePlan: m.plan,
      vcsPullReplaySnapshot: m.snapshot,
      vcsPullReplayStart: m.start,
    },
  };
});
vi.mock("@/features/vcs/ops", async (load) => ({
  ...(await load<typeof import("@/features/vcs/ops")>()),
  runOp: async (_: string, fn: () => Promise<unknown>) => fn(),
  saveAll: vi.fn(),
}));
import { showUpdateDialog } from "@/features/vcs/remoteUi";
import { VcsDialogHost } from "@/features/vcs/dialogs";
import { useVcs } from "@/features/vcs/store";
import { useProject } from "@/platform/project";

beforeEach(() => {
  vi.clearAllMocks();
  useProject.setState({ project: { root: "/p", name: "p", trusted: true } as never, settings: {} as never });
  useVcs.setState({ roots: ["/p"], root: "/p", repo: "/p", kinds: { "/p": "git" }, branch: null });
  m.plan.mockResolvedValue({ status: "ok", data: [{ root: "/p", parent: null, detachedSubmodule: false }] });
  m.snapshot.mockResolvedValue({
    status: "ok",
    data: {
      remote: "origin",
      merge: "refs/heads/main",
      trackingRef: "refs/remotes/origin/main",
      inspection: { branch: "main", localCommits: [], blockers: [] },
    },
  });
  m.start.mockResolvedValue({ status: "ok", data: { kind: "completed" } });
  m.save.mockResolvedValue(undefined);
  render(<VcsDialogHost />);
});
afterEach(cleanup);
async function selectReplay() {
  act(() => showUpdateDialog({ repo: "/p" }));
  fireEvent.click(screen.getByLabelText("Replay local commits"));
  fireEvent.click(screen.getByLabelText("Don't show again"));
  fireEvent.click(screen.getByRole("button", { name: "OK" }));
  await waitFor(() => expect(m.ask).toHaveBeenCalled());
}
it("persists replay settings only after snapshot confirmation", async () => {
  let confirm!: (value: { button: string }) => void;
  m.ask.mockReturnValue(
    new Promise((resolve) => {
      confirm = resolve;
    }),
  );
  await selectReplay();
  expect(m.save).not.toHaveBeenCalled();
  expect(m.start).not.toHaveBeenCalled();
  confirm({ button: "ok" });
  await waitFor(() => expect(m.save).toHaveBeenCalledWith("vcs.git.updateMethod", "replay"));
  expect(m.save).toHaveBeenCalledWith("vcs.confirmation.showUpdateOptions", false);
});
it("inspects every selected Git repository before the single confirmation", async () => {
  useVcs.setState({ roots: ["/p", "/other"], kinds: { "/p": "git", "/other": "git" } });
  m.plan.mockResolvedValue({
    status: "ok",
    data: [
      { root: "/p", parent: null, detachedSubmodule: false },
      { root: "/other", parent: null, detachedSubmodule: false },
    ],
  });
  m.ask.mockResolvedValue({ button: "cancel" });
  act(() => showUpdateDialog());
  fireEvent.click(screen.getByLabelText("Replay local commits"));
  fireEvent.click(screen.getByRole("button", { name: "OK" }));
  await waitFor(() => expect(m.ask).toHaveBeenCalledOnce());
  expect(m.snapshot.mock.calls.map(([repo]) => repo)).toEqual(["/p", "/other"]);
  expect(m.save).not.toHaveBeenCalled();
  expect(m.start).not.toHaveBeenCalled();
});
it("rejects a mixed-system update without skipping repositories or saving settings", async () => {
  useVcs.setState({ roots: ["/p", "/other"], kinds: { "/p": "git", "/other": "subversion" } });
  act(() => showUpdateDialog());
  fireEvent.click(screen.getByLabelText("Replay local commits"));
  fireEvent.click(screen.getByLabelText("Don't show again"));
  fireEvent.click(screen.getByRole("button", { name: "OK" }));
  expect(m.plan).not.toHaveBeenCalled();
  expect(m.ask).not.toHaveBeenCalled();
  expect(m.save).not.toHaveBeenCalled();
  expect(m.start).not.toHaveBeenCalled();
});
it("does not save replay settings when confirmation is cancelled", async () => {
  m.ask.mockResolvedValue({ button: "cancel" });
  await selectReplay();
  expect(m.save).not.toHaveBeenCalled();
  expect(m.start).not.toHaveBeenCalled();
});
