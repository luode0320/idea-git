import { act, cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { Commit_Serialize } from "@/bindings";
import { commands } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { DEFAULT_TODO_SETTINGS, useTodoSettings } from "@/platform/todo";
import { commitTodoRules } from "../commitTodo";
import { provideNotificationService } from "@/workbench/contributions";
import { installPostCommitChecks, startPostCommitChecks } from "../postCommitChecks";
import { PushCheckStatus } from "../PushCheckStatus";

const showTodoReview = vi.hoisted(() => vi.fn(() => true));
vi.mock("@/workbench/todoReview", () => ({ showTodoReview }));

let dispose: (() => void) | undefined;

afterEach(() => {
  cleanup();
  dispose?.();
  useProject.setState({ project: null });
  useTodoSettings.setState(DEFAULT_TODO_SETTINGS, true);
  showTodoReview.mockClear();
  vi.restoreAllMocks();
});

it("checks consecutive commits together and shows the result only for the selected outgoing commits", async () => {
  const notify = vi.fn();
  const expire = vi.fn();
  provideNotificationService({ notify, expire });
  useProject.setState({ project: { root: "/p" } as NonNullable<ReturnType<typeof useProject.getState>["project"]> });
  dispose = installPostCommitChecks();
  vi.spyOn(commands, "vcsLog").mockImplementation(async (_repo, query) => ({
    status: "ok",
    data: [
      {
        id: query.branch,
        parents: [query.branch === "second" ? "first" : "second"],
      } as Commit_Serialize,
    ],
  }));
  let finishEarlier!: () => void;
  const earlierPending = new Promise<Awaited<ReturnType<typeof commands.vcsCommitSelectionChanges>>>((resolve) => {
    finishEarlier = () => resolve({ status: "ok", data: [] });
  });
  const cancel = vi.spyOn(commands, "cancelRequest").mockResolvedValue(undefined);
  const original = "Original\n";
  const committed = "// TODO later\n";
  const load = vi
    .spyOn(commands, "vcsCommitSelectionChanges")
    .mockImplementationOnce(() => earlierPending)
    .mockResolvedValueOnce({
      status: "ok",
      data: [{ path: "a.ts", kind: "modified", oldPath: null, before: "before", after: "after" }],
    })
    .mockResolvedValueOnce({ status: "ok", data: [] });
  vi.spyOn(commands, "vcsFileAt").mockImplementation(async (path, rev) =>
    path.endsWith("/a.ts") && rev === "second"
      ? { status: "ok", data: committed }
      : { status: "ok", data: original },
  );
  vi.spyOn(commands, "vcsDiffEntries").mockResolvedValue({ status: "ok", data: [null] });
  vi.spyOn(commands, "vcsDiffHunks").mockResolvedValue([
    { kind: "modified", start: 0, lines: 1, oldStart: 0, oldLines: 1, oldText: original },
  ]);
  const settings = { todo: commitTodoRules({ ...DEFAULT_TODO_SETTINGS, filters: [] }) };
  const earlier = startPostCommitChecks("/p", "first", settings);
  await vi.waitFor(() => expect(load).toHaveBeenCalledTimes(1));
  const outgoing = [{ repo: "/p", commits: [{ id: "first" }] }];
  const onReview = vi.fn();
  const view = render(<PushCheckStatus outgoing={outgoing} onReview={onReview} />);
  expect(screen.getByText("Post-commit checks are still running")).toBeVisible();

  await act(() => startPostCommitChecks("/p", "second", settings));
  expect(cancel).toHaveBeenCalledOnce();
  expect(load).toHaveBeenLastCalledWith("/p", ["first", "second"], expect.anything());
  finishEarlier();
  await earlier;
  expect(screen.getByText(/1 TODO item in committed changes/)).toBeVisible();
  await act(async () => screen.getByRole("button", { name: "Review TODOs" }).click());
  expect(showTodoReview).toHaveBeenCalledOnce();
  expect(notify).toHaveBeenCalledOnce();
  view.rerender(<PushCheckStatus outgoing={[{ repo: "/other", commits: [{ id: "first" }] }]} onReview={onReview} />);
  expect(screen.queryByText("Post-commit checks failed")).toBeNull();

  await act(() => startPostCommitChecks("/p", "third", settings));
  expect(load).toHaveBeenLastCalledWith("/p", ["first", "second", "third"], expect.anything());
  view.rerender(<PushCheckStatus outgoing={outgoing} onReview={onReview} />);
  expect(screen.queryByText("Post-commit checks failed")).toBeNull();
  expect(expire).toHaveBeenCalledWith("vcs.postCommitChecks:/p");
});

it("keeps the captured filter and reports unreadable files beside successful snapshot reads", async () => {
  provideNotificationService({ notify: vi.fn() });
  useProject.setState({ project: { root: "/p" } as NonNullable<ReturnType<typeof useProject.getState>["project"]> });
  dispose = installPostCommitChecks();
  const releaseFilter = { id: "release", name: "Release", patternIds: ["fixme"] };
  useTodoSettings.setState({ filters: [releaseFilter] });
  const rules = commitTodoRules(useTodoSettings.getState(), releaseFilter.id);
  const original = "Original\n";
  const committed = "// FIXME block release\n// TODO later\n";
  vi.spyOn(commands, "vcsCommitSelectionChanges").mockResolvedValue({
    status: "ok",
    data: [
      { path: "a.ts", kind: "modified", oldPath: null, before: "before", after: "after" },
      { path: "locked.ts", kind: "modified", oldPath: null, before: "before", after: "after" },
    ],
  });
  vi.spyOn(commands, "vcsFileAt").mockImplementation(async (path, rev) =>
    path.endsWith("/locked.ts") && rev === "after"
      ? { status: "error", error: { kind: "io", message: "Object unavailable", data: null } }
      : { status: "ok", data: rev === "after" ? committed : original },
  );
  vi.spyOn(commands, "vcsDiffEntries").mockResolvedValue({ status: "ok", data: [null] });
  vi.spyOn(commands, "vcsDiffHunks").mockResolvedValue([
    { kind: "modified", start: 0, lines: 2, oldStart: 0, oldLines: 1, oldText: original },
  ]);

  const check = startPostCommitChecks("/p", "after", { todo: rules });
  useTodoSettings.setState({ filters: [] });
  await check;
  render(<PushCheckStatus outgoing={[{ repo: "/p", commits: [{ id: "after" }] }]} onReview={() => {}} />);
  expect(screen.getByText(/1 TODO item in committed changes\. Could not check 1 file/)).toBeVisible();
});
