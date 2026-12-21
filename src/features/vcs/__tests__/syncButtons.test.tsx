import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { BranchInfo } from "@/bindings";
import styles from "../SyncButtons.module.css";

const ipc = vi.hoisted(() => ({ branchInfo: vi.fn() }));
vi.mock("@/platform/ipc", async (original) => {
  const real = await original<typeof import("@/platform/ipc")>();
  return { ...real, commands: { ...real.commands, vcsBranchInfo: ipc.branchInfo } };
});

const actions = vi.hoisted(() => ({ executeAction: vi.fn(async () => true) }));
vi.mock("@/platform/actions", async (original) => ({
  ...(await original<typeof import("@/platform/actions")>()),
  executeAction: actions.executeAction,
}));

const editor = vi.hoisted(() => ({
  path: null as string | null,
  listeners: new Set<() => void>(),
}));
vi.mock("@/workbench/contributions", async (original) => ({
  ...(await original<typeof import("@/workbench/contributions")>()),
  maybeEditorService: () => ({
    activeInput: () => (editor.path ? { kind: "image", key: editor.path, path: editor.path } : null),
    onActiveInputChange: (fn: () => void) => {
      editor.listeners.add(fn);
      return () => editor.listeners.delete(fn);
    },
  }),
}));

import { PushButton, UpdateProjectButton } from "../SyncButtons";
import { useVcs } from "../store";

const primary = "/app";
const service = "/app/service";
const initial = useVcs.getState();
const trackedTip = { tracking: { remote: "origin", branch: "main" }, commit: "remote-1" };
const info = (overrides: Partial<BranchInfo> = {}): BranchInfo => ({
  head: "main",
  headCommit: "head-1",
  upstream: "origin/main",
  ahead: 0,
  behind: 0,
  operation: null,
  ...overrides,
});
const result = (data: BranchInfo) => ({ status: "ok", data });
const updateButton = () => screen.getByRole("button", { name: /Update Project/ });
const pushButton = () => screen.getByRole("button", { name: /Push/ });

beforeEach(() => {
  ipc.branchInfo.mockReset().mockResolvedValue(result(info()));
  actions.executeAction.mockClear();
  useVcs.setState({
    available: true,
    root: primary,
    roots: [primary],
    repo: primary,
    kinds: {},
    heads: { [primary]: { head: "main", headCommit: "head-1" } },
    branch: info(),
    branchRoot: primary,
    unfetched: new Map(),
  });
});

afterEach(() => {
  useVcs.setState(initial);
  editor.path = null;
});

describe("Title bar sync buttons", () => {
  it("lights Update Project for incoming commits and runs vcs.update", () => {
    useVcs.setState({ branch: info({ behind: 2 }) });
    render(<UpdateProjectButton />);
    const button = updateButton();
    expect(button).toHaveClass(styles.tool!);
    expect(button).toHaveAttribute("aria-label", "Update Project\n2 incoming commits");
    fireEvent.click(button);
    expect(actions.executeAction.mock.calls).toEqual([["vcs.update", undefined]]);
  });

  it("hides Update Project without incoming work", () => {
    const { container } = render(<UpdateProjectButton />);
    expect(container).toBeEmptyDOMElement();
    expect(screen.queryByRole("button", { name: /Update Project/ })).not.toBeInTheDocument();
  });

  it("lights Update Project for remote changes not fetched yet until the tracked tip moves", () => {
    useVcs.setState({
      branch: info({ trackedTip }),
      unfetched: new Map([
        [primary, new Map([["main", { branch: "main", trackedTip, advertisedCommit: "remote-2" }]])],
      ]),
    });
    render(<UpdateProjectButton />);
    expect(updateButton()).toHaveClass(styles.tool!);
    expect(updateButton()).toHaveAttribute("aria-label", "Update Project\nRemote changes available to fetch");
    act(() => useVcs.setState({ branch: info({ trackedTip: { ...trackedTip, commit: "remote-2" } }) }));
    expect(screen.queryByRole("button", { name: /Update Project/ })).not.toBeInTheDocument();
  });

  it("lights Push for local commits and runs vcs.push", () => {
    useVcs.setState({ branch: info({ ahead: 3 }) });
    render(<PushButton />);
    const button = pushButton();
    expect(button).toHaveClass(styles.tool!);
    expect(button).toHaveAttribute("aria-label", "Push\n3 outgoing commits");
    fireEvent.click(button);
    expect(actions.executeAction.mock.calls).toEqual([["vcs.push", undefined]]);
  });

  it("hides Push without unpushed commits", () => {
    const { container } = render(<PushButton />);
    expect(container).toBeEmptyDOMElement();
    expect(screen.queryByRole("button", { name: /Push/ })).not.toBeInTheDocument();
  });

  it("follows the outgoing count against the Push destination over the upstream ahead count", () => {
    useVcs.setState({
      branch: info({
        ahead: 3,
        outgoing: { count: 2, remote: "fork", branch: "review", reference: "refs/remotes/fork/review" },
      }),
    });
    render(<PushButton />);
    expect(pushButton()).toHaveClass(styles.tool!);
    expect(pushButton()).toHaveAttribute("aria-label", "Push\n2 outgoing commits");
    act(() =>
      useVcs.setState({
        branch: info({
          ahead: 3,
          outgoing: { count: 0, remote: "fork", branch: "review", reference: "refs/remotes/fork/review" },
        }),
      }),
    );
    expect(screen.queryByRole("button", { name: /Push/ })).not.toBeInTheDocument();
  });

  it("hides Push in a Subversion working copy", () => {
    useVcs.setState({ kinds: { [primary]: "subversion" }, branch: info({ behind: 1 }) });
    render(
      <>
        <UpdateProjectButton />
        <PushButton />
      </>,
    );
    expect(updateButton()).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Push/ })).not.toBeInTheDocument();
  });

  it("lights only for the active repository in a multi-repository project", async () => {
    const main = info({ ahead: 3 });
    const feature = info({ behind: 2, upstream: "upstream/main" });
    ipc.branchInfo.mockImplementation(async (repo: string) => result(repo === primary ? main : feature));
    useVcs.setState({
      roots: [primary, service],
      heads: { [primary]: main, [service]: feature },
      branch: main,
      branchRoot: primary,
    });
    editor.path = `${service}/diagram.png`;
    render(
      <>
        <UpdateProjectButton />
        <PushButton />
      </>,
    );
    await vi.waitFor(() => {
      expect(updateButton()).toHaveClass(styles.tool!);
      expect(updateButton()).toHaveAttribute("aria-label", "Update Project\n2 incoming commits");
    });
    expect(screen.queryByRole("button", { name: /Push/ })).not.toBeInTheDocument();
    expect(ipc.branchInfo.mock.calls.every(([repo]) => repo === service)).toBe(true);

    act(() => {
      editor.path = `${primary}/diagram.png`;
      for (const notify of editor.listeners) notify();
    });
    expect(screen.queryByRole("button", { name: /Update Project/ })).not.toBeInTheDocument();
    expect(pushButton()).toHaveClass(styles.tool!);
    expect(pushButton()).toHaveAttribute("aria-label", "Push\n3 outgoing commits");
  });
});
