import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  settings: [] as Array<[string, string, string]>,
}));

vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  const ok = (data: unknown) => Promise.resolve({ status: "ok" as const, data });
  return {
    ...real,
    commands: {
      ...real.commands,
      settingsSet: (scope: string, key: string, value: string) => {
        mocks.settings.push([scope, key, value]);
        return ok({});
      },
    },
  };
});

vi.mock("@/workbench/contributions", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/workbench/contributions")>()),
  maybeEditorService: () => ({ activePath: () => null }),
  toolWindowService: () => ({ show: () => undefined }),
}));

import { executeAction, getAction, isActionEnabled } from "@/platform/actions";
import { clearContext, getContext, setContext } from "@/platform/context";
import { useProject } from "@/platform/project";
import { registerVcsActions } from "../actions";
import { useVcs } from "../store";

let unregister: () => void;

beforeEach(() => {
  mocks.settings.length = 0;
  setContext("vcsAvailable", true);
  useProject.setState({ project: { name: "p", root: "/p", trusted: true, isGit: true, settings: {} } as never });
  useVcs.setState({ root: "/p", roots: ["/p", "/p/worktree/feature"], repo: "/p" });
  unregister = registerVcsActions();
});

afterEach(() => {
  unregister();
  useProject.setState({ project: null });
  useVcs.setState({ roots: [] });
  clearContext("vcsAvailable");
});

describe("Close Repository", () => {
  it("is available only when several repositories are open", () => {
    const action = getAction("vcs.closeRepository")!;
    expect(isActionEnabled(action, getContext(), "/p/worktree/feature")).toBe(true);
    useVcs.setState({ roots: ["/p"] });
    expect(isActionEnabled(action, getContext(), "/p")).toBe(false);
  });

  it("adds the relative mapping key to the project's excluded repositories", async () => {
    const ran = await executeAction("vcs.closeRepository", "/p/worktree/feature");
    expect(ran).toBe(true);
    expect(mocks.settings).toEqual([["project", "vcs.mappings.excluded", '["worktree/feature"]']]);
  });

  it("does not rewrite a repository that is already excluded", async () => {
    useProject.setState({
      project: { name: "p", root: "/p", trusted: true, isGit: true, settings: {} } as never,
      settings: { vcs: { mappings: { excluded: ["worktree/feature"], added: [] } } } as never,
    });
    await executeAction("vcs.closeRepository", "/p/worktree/feature");
    expect(mocks.settings).toEqual([]);
  });
});
