/**
 * Feature activation. Each feature exports `activate(): void | (() => void)`
 * that registers actions, tool windows, status items and services, returning
 * a disposer. The editor provides the editor service; app must install its launch
 * barrier before welcome can restore a remembered project.
 */
import { activate as projectTrust } from "./project-trust";
import { activate as remoteDev } from "./remote-dev";
import { activate as editor } from "@/editor/core";
import { activate as editorLsp } from "@/editor/lsp";
import { activate as app } from "./app";
import { activate as projectTree } from "./project-tree";
import { activate as search } from "./search";
import { activate as settings } from "./settings";
import { activate as ssh } from "./ssh";
import { activate as terminal } from "./terminal";
import { activate as vcs } from "./vcs";
import { activate as viewers } from "./viewers";
import { activate as vim } from "./vim";
import { activate as welcome } from "./welcome";

type Activate = () => void | (() => void);

const features: Array<[string, Activate]> = [
  ["project-trust", projectTrust],
  ["remote-dev", remoteDev],
  ["editor", editor],
  ["editor-lsp", editorLsp],
  ["app", app],
  ["welcome", welcome],
  ["project-tree", projectTree],
  ["search", search],
  ["vcs", vcs],
  ["settings", settings],
  ["ssh", ssh],
  ["terminal", terminal],
  ["viewers", viewers],
  ["vim", vim],
];

function activateAll(what: string, list: Array<[string, Activate]>): () => void {
  const disposers: Array<() => void> = [];
  for (const [name, activate] of list) {
    try {
      const d = activate();
      if (d) disposers.push(d);
    } catch (e) {
      console.error(`${what} of ${name} failed to activate`, e);
    }
  }
  return () => disposers.reverse().forEach((d) => d());
}

/**
 * What the phone's fixed pages (Editor, Git) and its header need. The rest
 * start when the user first reaches for them, so opening a project asks the desktop only for
 * what is on screen.
 */
const PHONE_STARTUP = new Set([
  "project-trust",
  "editor",
  "editor-lsp",
  // Images, media, binary files and Markdown previews in the editor.
  "viewers",
  "app",
  // The title's project popup, with Switch Project.
  "welcome",
  "search",
  "vcs",
  "settings",
]);

export function activateFeatures(): () => void {
  return activateAll("feature", features);
}

/** Features of the tool windows people pin to the phone's bar, so a pinned one starts alone. */
const TOOL_WINDOW_FEATURE: Readonly<Record<string, string>> = {
  project: "project-tree",
  // Already started with the fixed pages.
  find: "search",
  structure: "search",
  bookmarks: "search",
  notifications: "app",
  commit: "vcs",
  git: "vcs",
  terminal: "terminal",
};

/**
 * The phone's features: the fixed pages' now. `start(toolWindow)` starts the feature of that
 * tool window, or every other one when it is not known (More lists them all).
 */
export function activatePhoneFeatures(): { dispose: () => void; start: (toolWindow?: string) => void } {
  const started = new Set(PHONE_STARTUP);
  const disposers = [
    activateAll(
      "feature",
      features.filter(([name]) => started.has(name)),
    ),
  ];
  const startOnly = (names: (name: string) => boolean) => {
    const list = features.filter(([name]) => !started.has(name) && names(name));
    list.forEach(([name]) => started.add(name));
    if (list.length) disposers.push(activateAll("feature", list));
  };
  return {
    dispose: () => disposers.reverse().forEach((d) => d()),
    start: (toolWindow) => {
      const feature = toolWindow && TOOL_WINDOW_FEATURE[toolWindow];
      startOnly(feature ? (name) => name === feature : () => true);
    },
  };
}
