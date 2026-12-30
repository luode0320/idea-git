import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FileStatus } from "@/bindings";

vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  return { ...real, call: vi.fn(async () => null) };
});

vi.mock("../DiffEditor", () => ({ DiffEditor: () => <div /> }));

import { setContext } from "@/platform/context";
import { commands } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { registerVcsActions } from "../actions";
import { initialChangelists, useChangelists } from "../changelists";
import type { CheckState } from "../changes";
import { useCommit } from "../commitStore";
import { ChangesTree } from "../CommitView";
import { useVcs } from "../store";

const file = (rel: string, staged: FileStatus["staged"], unstaged: FileStatus["unstaged"]): FileStatus => ({
  path: `/p/${rel}`,
  relPath: rel,
  staged,
  unstaged,
  renamedFrom: null,
});

describe("staging the checked changes from the Commit toolbar", () => {
  let unregister: () => void;

  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    setContext("vcsAvailable", true);
    unregister = registerVcsActions();
    useProject.setState({
      project: { name: "p", root: "/p", trusted: true, isGit: true, settings: {} } as never,
      settings: { vcs: { git: { stagingArea: false }, commit: { nonModal: true } } } as never,
    });
    useChangelists.setState({ state: initialChangelists() });
    useCommit.setState({ groupByDir: false, groupByStaging: true, selection: [] });
    useVcs.setState({
      root: "/p",
      repo: "/p",
      roots: ["/p"],
      kinds: {},
      heads: {},
      status: [
        file("src/Checked.kt", null, "modified"),
        file("src/Partial.kt", "modified", "modified"),
        file("src/Hunks.kt", null, "modified"),
        file("src/Skipped.kt", null, "modified"),
        file("src/New.kt", null, "untracked"),
      ],
    });
    useCommit.setState({
      checks: new Map<string, CheckState>([
        ["/p/src/Hunks.kt", "hunks"],
        ["/p/src/Skipped.kt", "none"],
        ["/p/src/New.kt", "all"],
      ]),
    });
  });

  afterEach(() => {
    unregister();
    vi.restoreAllMocks();
    setContext("vcsAvailable", false);
    cleanup();
  });

  it("stages fully checked files with unstaged content, including checked untracked files", async () => {
    const stageCommand = vi.spyOn(commands, "vcsStage").mockResolvedValue({ status: "ok", data: null });
    render(<ChangesTree mode="commit" />);
    const button = screen.getByRole("button", { name: "Stage Checked Changes" });
    await act(async () => {
      fireEvent.click(button);
    });
    expect(stageCommand).toHaveBeenCalledWith(["/p/src/Checked.kt", "/p/src/New.kt"]);
  });

  it("disables the button when no checked change has an unstaged side", () => {
    useCommit.setState({
      checks: new Map<string, CheckState>([
        ["/p/src/Checked.kt", "none"],
        ["/p/src/Partial.kt", "none"],
        ["/p/src/Hunks.kt", "none"],
        ["/p/src/Skipped.kt", "none"],
        ["/p/src/New.kt", "none"],
      ]),
    });
    render(<ChangesTree mode="commit" />);
    expect(screen.getByRole("button", { name: "Stage Checked Changes" })).toBeDisabled();
  });
});
