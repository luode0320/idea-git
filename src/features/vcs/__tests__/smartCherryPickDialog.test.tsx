import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { FileStatus } from "@/bindings";
import { usePlatform } from "@/platform/platformInfo";
import { useProject } from "@/platform/project";
import { VcsDialogHost } from "../dialogs";
import { reviewLocalChanges, type AffectedFiles } from "../LocalChangesReviewDialog";
import { useVcs } from "../store";

const mocks = vi.hoisted(() => ({ openDiff: vi.fn(), rollback: vi.fn() }));
vi.mock("../diffDialog", () => ({ openDiffDialog: mocks.openDiff }));
vi.mock("../changeOps", async (original) => ({
  ...(await original<typeof import("../changeOps")>()),
  showRollbackDialog: mocks.rollback,
}));

const change = (repo: string, staged: FileStatus["staged"], unstaged: FileStatus["unstaged"]): FileStatus => ({
  path: `${repo}/same.txt`,
  relPath: "same.txt",
  staged,
  unstaged,
  renamedFrom: null,
});
const a = change("/p/repo-a", null, "modified");
const b = change("/p/repo-b", "modified", "modified");
const affected: AffectedFiles[] = [
  ["/p/repo-a", ["same.txt"]],
  ["/p/repo-b", ["same.txt"]],
];
const conflicts: AffectedFiles[] = [
  ["/p/repo-a", ["same.txt"]],
  ["/p/repo-b", ["same.txt"]],
];
const warning =
  "Restoring your local changes after cherry-pick may conflict in these files. You will need to resolve the conflicts yourself.";

beforeEach(() => {
  mocks.openDiff.mockReset();
  mocks.rollback.mockReset();
  usePlatform.setState({ os: "windows" });
  useProject.setState({ settings: null });
  useVcs.setState({
    available: false,
    root: "/p",
    roots: ["/p/repo-a", "/p/repo-b"],
    status: [a, b],
  });
});

afterEach(() => useProject.setState({ settings: null }));

it("shows cherry-pick copy, the conflict warning and approves smart mode", async () => {
  render(<VcsDialogHost />);
  const decision = reviewLocalChanges("cherryPick", affected, true, conflicts);
  const prompt = await screen.findByRole("dialog", { name: "Git Cherry-Pick Problem" });
  expect(
    within(prompt).getByText(
      "Cherry-pick is blocked by the local changes in these files. Smart Cherry-Pick saves them and restores them afterwards.",
    ),
  ).toBeTruthy();
  expect(within(prompt).queryByText("Git Merge Problem")).toBeNull();
  expect(within(prompt).queryByRole("button", { name: "Smart Merge" })).toBeNull();
  expect(
    within(prompt).getByText("Smart Cherry-Pick shelves your changes and restores them after cherry-picking."),
  ).toBeTruthy();
  const tree = within(prompt).getByRole("tree", { name: "Changed files" });
  expect(within(tree).getByRole("treeitem", { name: "repo-a" })).toBeTruthy();
  expect(within(tree).getByRole("treeitem", { name: "repo-b" })).toBeTruthy();
  const alert = within(prompt).getByRole("alert");
  expect(within(alert).getByText(warning)).toBeTruthy();
  expect(
    within(alert)
      .getAllByRole("listitem")
      .map((item) => item.textContent),
  ).toEqual(["repo-a/same.txt", "repo-b/same.txt"]);
  fireEvent.click(within(prompt).getByRole("button", { name: "Smart Cherry-Pick" }));
  expect(await decision).toEqual({ mode: "smart", files: affected });
});

it("follows the project policy in the smart hint", async () => {
  useProject.setState({ settings: { vcs: { git: { saveChangesPolicy: "stash" } } } });
  render(<VcsDialogHost />);
  const decision = reviewLocalChanges("cherryPick", affected, true);
  const prompt = await screen.findByRole("dialog", { name: "Git Cherry-Pick Problem" });
  expect(
    within(prompt).getByText("Smart Cherry-Pick stashes your changes and restores them after cherry-picking."),
  ).toBeTruthy();
  expect(
    within(prompt).queryByText("Smart Cherry-Pick shelves your changes and restores them after cherry-picking."),
  ).toBeNull();
  fireEvent.click(within(prompt).getByRole("button", { name: "Don't Cherry-Pick" }));
  expect(await decision).toBeNull();
});

it("hides the conflict warning when no conflicts are expected", async () => {
  render(<VcsDialogHost />);
  const decision = reviewLocalChanges("cherryPick", affected, true);
  const prompt = await screen.findByRole("dialog", { name: "Git Cherry-Pick Problem" });
  expect(within(prompt).queryByRole("alert")).toBeNull();
  expect(within(prompt).queryByText(warning)).toBeNull();
  fireEvent.click(within(prompt).getByRole("button", { name: "Don't Cherry-Pick" }));
  expect(await decision).toBeNull();
});

it("returns null from the cancel button", async () => {
  render(<VcsDialogHost />);
  const decision = reviewLocalChanges("cherryPick", affected, true, conflicts);
  const prompt = await screen.findByRole("dialog", { name: "Git Cherry-Pick Problem" });
  fireEvent.click(within(prompt).getByRole("button", { name: "Don't Cherry-Pick" }));
  expect(await decision).toBeNull();
});

it("returns null on Escape", async () => {
  render(<VcsDialogHost />);
  const decision = reviewLocalChanges("cherryPick", affected, true, conflicts);
  await screen.findByRole("dialog", { name: "Git Cherry-Pick Problem" });
  act(() => {
    fireEvent.keyDown(document, { key: "Escape" });
  });
  expect(await decision).toBeNull();
});

it("returns null from the title bar close button", async () => {
  render(<VcsDialogHost />);
  const decision = reviewLocalChanges("cherryPick", affected, true, conflicts);
  const prompt = await screen.findByRole("dialog", { name: "Git Cherry-Pick Problem" });
  fireEvent.click(within(prompt).getByRole("button", { name: "Close" }));
  expect(await decision).toBeNull();
});

it("drops rolled back conflict files and returns normal after every file is gone", async () => {
  let finish!: () => void;
  mocks.rollback.mockImplementation((_files, done: () => void) => (finish = done));
  render(<VcsDialogHost />);
  const decision = reviewLocalChanges("cherryPick", affected, true, conflicts);
  const prompt = await screen.findByRole("dialog", { name: "Git Cherry-Pick Problem" });
  fireEvent.click(within(prompt).getByRole("button", { name: "Rollback…" }));
  expect(mocks.rollback).toHaveBeenCalledExactlyOnceWith([a], expect.any(Function));
  await act(async () => {
    useVcs.setState({ status: [b] });
    finish();
  });
  const alert = within(prompt).getByRole("alert");
  expect(
    within(alert)
      .getAllByRole("listitem")
      .map((item) => item.textContent),
  ).toEqual(["repo-b/same.txt"]);
  expect(within(alert).queryByText("repo-a/same.txt")).toBeNull();
  fireEvent.click(within(prompt).getByRole("button", { name: "Rollback…" }));
  expect(mocks.rollback).toHaveBeenLastCalledWith([b], expect.any(Function));
  await act(async () => {
    useVcs.setState({ status: [] });
    finish();
  });
  expect(within(prompt).queryByRole("alert")).toBeNull();
  fireEvent.click(within(prompt).getByRole("button", { name: "Cherry-Pick" }));
  expect(await decision).toEqual({ mode: "normal", files: [] });
});
