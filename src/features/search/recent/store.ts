import { create } from "zustand";
import { loadJson, saveJson } from "../common/open";

export type RecentPopupKind = "files" | "locations";

interface RecentPopupState {
  open: RecentPopupKind | null;
  /** Recent Files: only files edited this session (⌘E again). */
  editedOnly: boolean;
  /** Recent Locations: only locations with changes (⇧⌘E again). */
  changedOnly: boolean;
  session: number;
  /** Opened by ⌃⇥ (IDEA Switcher): releasing Ctrl opens the selection. */
  switcher: boolean;
  /** Net ⌃⇥ / ⌃⇧⇥ presses since the switcher opened. */
  step: number;
}

export const useRecentPopup = create<RecentPopupState>(() => ({
  open: null,
  editedOnly: false,
  changedOnly: false,
  session: 0,
  switcher: false,
  step: 0,
}));

export function showRecentPopup(kind: RecentPopupKind) {
  const s = useRecentPopup.getState();
  if (s.open === kind) {
    if (kind === "files") useRecentPopup.setState({ editedOnly: !s.editedOnly });
    else useRecentPopup.setState({ changedOnly: !s.changedOnly });
    return;
  }
  useRecentPopup.setState({
    open: kind,
    editedOnly: false,
    changedOnly: false,
    session: s.session + 1,
    switcher: false,
    step: 0,
  });
}

/** ⌃⇥ / ⌃⇧⇥: opens the switcher, or moves its selection while Ctrl is held. */
export function cycleSwitcher(delta: 1 | -1) {
  const s = useRecentPopup.getState();
  if (s.open === "files" && s.switcher) {
    useRecentPopup.setState({ step: s.step + delta });
    return;
  }
  // The first press selects the previous file (the initial index), ⌃⇧⇥ the oldest.
  useRecentPopup.setState({
    open: "files",
    editedOnly: false,
    changedOnly: false,
    session: s.session + 1,
    switcher: true,
    step: delta < 0 ? -1 : 0,
  });
}

export function hideRecentPopup() {
  useRecentPopup.setState({ open: null });
}

// --- recent files ----------------------------------------------------------

const RECENT_FILES_KEY_PREFIX = "openidea.recentFiles.v1:";
const RECENT_FILES_LIMIT = 50;

interface RecentFilesState {
  scope: string | null;
  /** Most recently activated first. */
  paths: string[];
  /** False until the project's list is loaded; the popup shows its empty state only then. */
  loaded: boolean;
}

export const useRecentFiles = create<RecentFilesState>(() => ({
  scope: null,
  paths: [],
  loaded: false,
}));

function recentPaths(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const out: string[] = [];
  for (const path of value) if (typeof path === "string" && path && !out.includes(path)) out.push(path);
  return out.slice(0, RECENT_FILES_LIMIT);
}

export function loadRecentFiles(scope: string | null) {
  const paths = scope ? recentPaths(loadJson<unknown>(RECENT_FILES_KEY_PREFIX + scope, [])) : [];
  useRecentFiles.setState({ scope, paths, loaded: true });
}

function saveRecentFiles(scope: string | null, paths: string[]) {
  if (scope) saveJson(RECENT_FILES_KEY_PREFIX + scope, paths);
}

/** Recent Files is ordered by last activation (IDEA): switching to an open tab moves it to the top. */
export function markRecent(path: string) {
  const { scope, paths } = useRecentFiles.getState();
  if (paths[0] === path) return;
  const next = [path, ...paths.filter((p) => p !== path)].slice(0, RECENT_FILES_LIMIT);
  useRecentFiles.setState({ paths: next });
  saveRecentFiles(scope, next);
}

export function removeRecentFile(path: string) {
  const { scope, paths } = useRecentFiles.getState();
  if (!paths.includes(path)) return;
  const next = paths.filter((p) => p !== path);
  useRecentFiles.setState({ paths: next });
  saveRecentFiles(scope, next);
}
