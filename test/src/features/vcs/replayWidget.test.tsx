import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";

const mocks = vi.hoisted(() => ({ state: vi.fn() }));
vi.mock("@/platform/ipc", async (load) => ({
  ...(await load<typeof import("@/platform/ipc")>()),
  call: (x: unknown) => x,
  commands: { vcsPullReplayState: mocks.state },
}));
vi.mock("@/features/vcs/operations", () => ({
  inProgress: (op: string | null) => op,
  controlLabel: (op: string, action: string) => `${action} ${op}`,
  controlOperation: vi.fn(),
}));
vi.mock("@/features/vcs/pullReplay", () => ({ controlPullReplay: vi.fn() }));
import { MergeRebaseWidget } from "@/features/vcs/MergeRebaseWidget";
import { useVcs } from "@/features/vcs/store";

afterEach(cleanup);
it.each(["saved", "restoreConflicts", "moving"])("only offers recovery during %s", async (phase) => {
  mocks.state.mockResolvedValue({ phase });
  useVcs.setState({ root: "/p", roots: ["/p"], repo: "/p", branch: null, status: [], resolvedConflicts: new Set() });
  render(<MergeRebaseWidget />);
  expect(await screen.findByLabelText("Recover Pull Replay")).toBeTruthy();
  expect(screen.queryByLabelText("Abort Pull Replay")).toBeNull();
  expect(screen.queryByLabelText("Continue Pull Replay")).toBeNull();
});
it.each(["saving", "restoring"])("does not offer recovery while %s is ambiguous", async (phase) => {
  mocks.state.mockResolvedValue({ phase });
  useVcs.setState({ root: "/p", roots: ["/p"], repo: "/p", branch: null, status: [], resolvedConflicts: new Set() });
  render(<MergeRebaseWidget />);
  expect(await screen.findByText("Pull replay requires manual recovery")).toBeTruthy();
  expect(screen.queryByLabelText("Recover Pull Replay")).toBeNull();
  expect(screen.queryByLabelText("Abort Pull Replay")).toBeNull();
});
it("offers recovery when picking lacks a recorded checkpoint", async () => {
  mocks.state.mockResolvedValue({
    phase: "picking",
    pauseCommit: null,
    pauseHead: null,
    pauseIndexHash: null,
    backupRef: "refs/backup",
  });
  useVcs.setState({
    root: "/p",
    roots: ["/p"],
    repo: "/p",
    branch: { operation: "cherry-pick" } as never,
    status: [],
    resolvedConflicts: new Set(),
  });
  render(<MergeRebaseWidget />);
  expect(await screen.findByLabelText("Recover Pull Replay")).toBeTruthy();
  expect(screen.queryByText("Pull replay requires manual recovery")).toBeNull();
  expect(screen.queryByLabelText("Abort Pull Replay")).toBeNull();
  expect(screen.queryByLabelText("Continue Pull Replay")).toBeNull();
});
it("offers replay-specific controls for picking with a cherry-pick operation", async () => {
  mocks.state.mockResolvedValue({ phase: "picking", pauseCommit: "abc", pauseHead: "head", pauseIndexHash: "index" });
  useVcs.setState({
    root: "/p",
    roots: ["/p"],
    repo: "/p",
    branch: { operation: "cherry-pick" } as never,
    status: [],
    resolvedConflicts: new Set(),
  });
  render(<MergeRebaseWidget />);
  expect(await screen.findByLabelText("Abort Pull Replay")).toBeTruthy();
  expect(screen.getByLabelText("Continue Pull Replay")).toBeTruthy();
});
