import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

const m = vi.hoisted(() => ({ start: vi.fn() }));

vi.mock("@tauri-apps/api/core", async (load) => ({
  ...(await load<typeof import("@tauri-apps/api/core")>()),
  Channel: class {},
}));
vi.mock("@/platform/ipc", async (load) => {
  const real = await load<typeof import("@/platform/ipc")>();
  return {
    ...real,
    commands: {
      ...real.commands,
      vcsBranchInfo: async () => ({
        status: "ok",
        data: {
          head: "main",
          headCommit: "abc",
          upstream: "origin/main",
          upstreamTracking: { remote: "origin", branch: "main" },
          ahead: 0,
          behind: 0,
          operation: null,
        },
      }),
      vcsRemotes: async () => ({
        status: "ok",
        data: [{ name: "origin", url: "https://example.invalid/repo.git" }],
      }),
      vcsBranches: async () => ({
        status: "ok",
        data: [
          {
            name: "main",
            remote: false,
            current: true,
            upstream: "origin/main",
            ahead: 0,
            behind: 0,
            lastCommitMs: null,
            commit: "abc",
          },
          {
            name: "origin/main",
            remote: true,
            current: false,
            upstream: null,
            ahead: 0,
            behind: 0,
            lastCommitMs: null,
            commit: "abc",
          },
        ],
      }),
      vcsGitVersion: async () => ({ status: "ok", data: { version: "git version 2.20.0", path: "git" } }),
    },
  };
});
vi.mock("@/features/vcs/pullReplay", () => ({ startPullReplay: m.start }));
vi.mock("@/features/vcs/ops", async (load) => ({
  ...(await load<typeof import("@/features/vcs/ops")>()),
  saveAll: vi.fn(),
}));

import { showPullDialog } from "@/features/vcs/gitMenuDialogs";
import { VcsDialogHost } from "@/features/vcs/dialogs";
import { useVcs } from "@/features/vcs/store";
import { useProject } from "@/platform/project";

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  localStorage.setItem("gitidea.vcs.pullOptions:/p", JSON.stringify(["noVerify"]));
  useProject.setState({ project: { root: "/p", name: "p", trusted: true } as never, settings: {} as never });
  useVcs.setState({
    roots: ["/p"],
    root: "/p",
    repo: "/p",
    kinds: { "/p": "git" },
    unavailableRoots: [],
    branch: null,
  });
  render(<VcsDialogHost />);
});
afterEach(cleanup);

it("starts Replay despite a hidden noVerify option left by a newer Git", async () => {
  act(() => showPullDialog("/p"));
  fireEvent.click(screen.getByLabelText("Replay local commits"));
  const pull = screen.getByRole("button", { name: "Pull" });
  await waitFor(() => expect(pull.hasAttribute("disabled")).toBe(false));
  fireEvent.click(pull);
  await waitFor(() => expect(m.start).toHaveBeenCalledWith("/p", { remote: "origin", branch: "main" }));
  expect(screen.queryByText("Pull replay requires the current branch upstream and no pull options")).toBeNull();
});
