import { act, render, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";

const m = vi.hoisted(() => ({ state: vi.fn() }));
vi.mock("@/platform/ipc", () => ({ call: (value: unknown) => value, commands: { vcsPullReplayState: m.state } }));
vi.mock("@/platform/remote", async () => {
  const { create } = await import("zustand");
  return { useRemote: create<{ session: { commands: string[] } | null }>(() => ({ session: null })) };
});
vi.mock("@/features/vcs/store", async () => {
  const { create } = await import("zustand");
  return {
    currentRepoRoot: () => "/p",
    useVcs: create(() => ({ branch: null, status: [], resolvedConflicts: new Set(), remoteBusy: null })),
  };
});
vi.mock("@/features/vcs/operations", () => ({
  inProgress: () => null,
  controlOperation: vi.fn(),
  controlLabel: vi.fn(),
}));
vi.mock("@/features/vcs/pullReplay", () => ({ controlPullReplay: vi.fn() }));
vi.mock("@/platform/i18n", () => ({ tx: (text: string) => text }));
vi.mock("@/platform/actions", () => ({ executeAction: vi.fn() }));
vi.mock("@/ui", () => ({ Icon: () => null }));

import { useRemote } from "@/platform/remote";
import { MergeRebaseWidget } from "@/features/vcs/MergeRebaseWidget";

afterEach(() => {
  useRemote.setState({ session: null });
  vi.clearAllMocks();
});

it("starts polling after reconnecting the same repository to a host with replay support", async () => {
  m.state.mockResolvedValue(null);
  useRemote.setState({ session: { commands: [] } as never });
  const view = render(<MergeRebaseWidget />);
  expect(m.state).not.toHaveBeenCalled();
  act(() => useRemote.setState({ session: { commands: ["vcs_pull_replay_state"] } as never }));
  await waitFor(() => expect(m.state).toHaveBeenCalledWith("/p"));
  view.unmount();
});
