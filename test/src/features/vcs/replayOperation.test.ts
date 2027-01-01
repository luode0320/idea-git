import { expect, it, vi } from "vitest";
const mocks = vi.hoisted(() => ({ state: vi.fn(), control: vi.fn(), refresh: vi.fn(), notify: vi.fn() }));
vi.mock("@/platform/ipc", async (load) => {
  const real = await load<typeof import("@/platform/ipc")>();
  return { ...real, call: (value: unknown) => value, commands: { ...real.commands, vcsPullReplayState: mocks.state } };
});
vi.mock("@/features/vcs/store", async (load) => ({
  ...(await load<typeof import("@/features/vcs/store")>()),
  refreshNow: mocks.refresh,
}));
vi.mock("@/features/vcs/pullReplay", () => ({ controlPullReplay: mocks.control }));
vi.mock("@/workbench/contributions", async (load) => ({
  ...(await load<typeof import("@/workbench/contributions")>()),
  notifications: () => ({ notify: mocks.notify }),
}));
import { controlOperation } from "@/features/vcs/operations";
import { useVcs } from "@/features/vcs/store";

it("does not discard a reviewed commit draft when continuing replay", async () => {
  mocks.control.mockClear();
  mocks.notify.mockClear();
  mocks.state.mockResolvedValue({ phase: "picking", pauseCommit: "abc", pauseHead: "head", pauseIndexHash: "index" });
  mocks.refresh.mockResolvedValue(undefined);
  useVcs.setState({ root: "/p", roots: ["/p"], repo: "/p", operations: { "/p": "cherry-pick" } });
  await controlOperation("continue", "cherry-pick", "/p", {
    message: "edited",
    paths: new Set(),
    options: { author: "Example" },
  } as never);
  expect(mocks.control).not.toHaveBeenCalled();
  expect(mocks.notify).toHaveBeenCalledWith(
    expect.objectContaining({ title: "Pull replay cannot use the commit draft; use Continue Pull Replay" }),
  );
});
it("does not convert Abort Rebase to replay abort during cherry-pick", async () => {
  mocks.control.mockClear();
  mocks.state.mockResolvedValue({ phase: "picking" });
  mocks.refresh.mockResolvedValue(undefined);
  useVcs.setState({ root: "/p", roots: ["/p"], repo: "/p", operations: { "/p": "cherry-pick" } });
  await controlOperation("abort", "rebase", "/p");
  expect(mocks.control).not.toHaveBeenCalled();
});
