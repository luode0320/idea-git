/**
 * Review mode (IntelliJ's `GHPROnCurrentBranchService` with `GHPRReviewInEditorController`):
 * when the checked-out branch tracks the head of an open pull request of the connected
 * repository,
 *
 * - editors of the pull request's files show its review (`editor.tsx`) with the "Review Mode"
 *   group at their top-right;
 * - "Show Review Diff" opens the pull request's diff of the file.
 *
 * Provides the `showCurrentBranchPullRequest`, `updateReviewBranch`, `toggleReviewMode` and
 * `isReviewModeOn` handlers behind the `github.pullRequest.showInToolWindow`,
 * `.updateBranch` and `.reviewMode` actions.
 */
import { registerEditorContribution } from "@/editor/api";
import { useVcs } from "@/features/vcs/store";
import { registerActions } from "@/platform/actions";
import { setContext } from "@/platform/context";
import { useProject } from "@/platform/project";
import { registerMenuGroup } from "@/workbench/contributions";
import { refreshConnection, useGhRepository } from "../data/repository";
import { provideGithubHandler } from "../toolwindow/handlers";
import { openPullRequest } from "../toolwindow/open";
import { activeReviewFile, reviewModeEditorExtension, trackActiveReviewEditor } from "./editor";
import { reloadReviewModeSettings, setReviewModeEnabled, useReviewModeSettings } from "./settings";
import { trackCurrentBranchPullRequest, updateReviewBranch, useReviewBranch } from "./state";

/** IntelliJ connects on start (`loginIfPossible`): the current branch's pull request is looked up without the tool window. */
function connectEagerly(): () => void {
  const tryConnect = () => {
    const g = useGhRepository.getState();
    if (useVcs.getState().available && useProject.getState().project && !g.availability && !g.checking)
      void refreshConnection();
  };
  const unsubs = [
    useVcs.subscribe((s, prev) => {
      if (s.available !== prev.available) tryConnect();
    }),
    useProject.subscribe((s, prev) => {
      if (s.project?.root !== prev.project?.root) {
        reloadReviewModeSettings();
        // The connection is reset by the feature's own subscription first.
        queueMicrotask(tryConnect);
      }
    }),
  ];
  tryConnect();
  return () => unsubs.forEach((u) => u());
}

export function activateReviewMode(): () => void {
  const disposers = [
    trackCurrentBranchPullRequest(),
    connectEagerly(),
    trackActiveReviewEditor(),
    registerEditorContribution({ id: "github.reviewMode", order: 58, extensions: reviewModeEditorExtension }),
    useReviewBranch.subscribe((s, prev) => {
      if (s.number === prev.number) return;
      setContext("githubCurrentBranchPullRequest", s.number !== null);
    }),
    provideGithubHandler("showCurrentBranchPullRequest", () => {
      const n = useReviewBranch.getState().number;
      if (n !== null) void openPullRequest(n);
    }),
    provideGithubHandler("updateReviewBranch", () => void updateReviewBranch()),
    provideGithubHandler("toggleReviewMode", () => setReviewModeEnabled(!useReviewModeSettings.getState().enabled)),
    provideGithubHandler("isReviewModeOn", () => useReviewModeSettings.getState().enabled),
    registerActions([
      {
        // Code.Review.Editor.Show.Diff
        id: "github.pullRequest.reviewMode.showDiff",
        title: "Show Review Diff",
        category: "GitHub",
        icon: "diff",
        when: "projectOpen && githubConnected && githubCurrentBranchPullRequest",
        run: () => activeReviewFile()?.showDiff(),
      },
    ]),
    registerMenuGroup({
      id: "github.reviewMode",
      menus: ["editor"],
      order: 60,
      items: () => (activeReviewFile() ? [{ kind: "action", action: "github.pullRequest.reviewMode.showDiff" }] : []),
    }),
  ];
  return () => {
    disposers.reverse().forEach((d) => d());
    setContext("githubCurrentBranchPullRequest", false);
  };
}
