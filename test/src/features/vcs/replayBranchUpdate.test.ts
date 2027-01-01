import { beforeEach, expect, it, vi } from "vitest";

const m = vi.hoisted(() => ({
  head: vi.fn(),
  replay: vi.fn(),
  saveAll: vi.fn(),
  update: vi.fn(),
  remote: vi.fn(),
  notify: vi.fn(),
}));
vi.mock("@/platform/ipc", async (load) => {
  const real = await load<typeof import("@/platform/ipc")>();
  return { ...real, commands: { ...real.commands, vcsBranchInfo: m.head } };
});
vi.mock("@/features/vcs/ops", async (load) => ({
  ...(await load<typeof import("@/features/vcs/ops")>()),
  saveAll: m.saveAll,
  runBranchUpdates: m.update,
  runRemoteRound: m.remote,
}));
vi.mock("@/features/vcs/pullReplay", () => ({ startPullReplay: m.replay }));
vi.mock("@/workbench/contributions", async (load) => ({
  ...(await load<typeof import("@/workbench/contributions")>()),
  notifications: () => ({ notify: m.notify }),
}));
import { updateBranches } from "@/features/vcs/branchOps";
import { useVcs } from "@/features/vcs/store";
import { useProject } from "@/platform/project";

const target = (name: string, repo = "/p", remote = false) => ({ repo, branch: { name, remote } });
beforeEach(() => {
  vi.resetAllMocks();
  useProject.setState({
    project: { root: "/p" } as never,
    settings: { vcs: { git: { updateMethod: "replay" } } } as never,
  });
  useVcs.setState({ root: "/p", roots: ["/p"], repo: "/p" });
  m.head.mockResolvedValue({ status: "ok", data: { head: "main", upstream: "origin/main" } });
});
it("dispatches the selected current branch to replay without saving before confirmation", async () => {
  await updateBranches([target("main")]);
  expect(m.replay).toHaveBeenCalledWith("/p", undefined, undefined, "main");
  expect(m.saveAll).not.toHaveBeenCalled();
  expect(m.update).not.toHaveBeenCalled();
  expect(m.remote).not.toHaveBeenCalled();
});
it.each([
  ["unchecked branch", [target("topic")]],
  ["multiple repositories", [target("main"), target("main", "/other")]],
  ["mixed branches", [target("main"), target("topic")]],
  ["mixed remote target", [target("main"), target("origin/main", "/p", true)]],
  ["remote-only target", [target("origin/main", "/p", true)]],
])("rejects %s before any mutation", async (_name, targets) => {
  await updateBranches(targets);
  expect(m.notify).toHaveBeenCalled();
  expect(m.replay).not.toHaveBeenCalled();
  expect(m.saveAll).not.toHaveBeenCalled();
  expect(m.update).not.toHaveBeenCalled();
  expect(m.remote).not.toHaveBeenCalled();
});
it("fails closed when current branch information cannot be read", async () => {
  m.head.mockRejectedValue(new Error("unavailable"));
  await updateBranches([target("main")]);
  expect(m.notify).toHaveBeenCalled();
  expect(m.replay).not.toHaveBeenCalled();
  expect(m.saveAll).not.toHaveBeenCalled();
});
it("rejects a current branch without upstream", async () => {
  m.head.mockResolvedValue({ status: "ok", data: { head: "main", upstream: null, upstreamTracking: null } });
  await updateBranches([target("main")]);
  expect(m.notify).toHaveBeenCalled();
  expect(m.replay).not.toHaveBeenCalled();
  expect(m.saveAll).not.toHaveBeenCalled();
});
