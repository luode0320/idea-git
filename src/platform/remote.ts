/**
 * Remote project locations and state.
 *
 * Remote development is not part of this build: `connectRemote` fails honestly.
 * The state, location helpers and recent-remote list stay so saved locations and
 * window titles keep rendering.
 */
import { Channel } from "@tauri-apps/api/core";
import { create } from "zustand";
import { invokeLocal } from "./tauriCore";
import { commands, isTauri, type Settings } from "./ipc";
import { basename, useProject } from "./project";

export type RemoteTarget =
  | { kind: "ssh"; config: string }
  | { kind: "wsl"; distro: string }
  | { kind: "devContainer"; folder: string; config: string };

export interface RemoteSession {
  target: RemoteTarget;
  root: string;
  host: string;
  os: string;
  commands: string[];
  idlePolicy?: string | null;
  takenOver?: boolean;
}

export type RemoteStage =
  | "connecting"
  | "container"
  | "checking"
  | "downloading"
  | "uploading"
  | "starting"
  | "opening";

export interface RemoteProgress {
  stage: RemoteStage;
  fraction: number | null;
}

interface RemoteState {
  session: RemoteSession | null;
  /** The host the connection was lost to (the window's project is unreachable), else null. */
  lost: string | null;
  takenOver: boolean;
  /** A reconnection to the lost host is in progress. */
  reconnecting: boolean;
}

export const useRemote = create<RemoteState>(() => ({
  session: null,
  lost: null,
  takenOver: false,
  reconnecting: false,
}));

let nextChannel = 1;

/**
 * The arguments with each `Channel` replaced by `{ $channel: id }`, and the
 * channels by id (their values come back tagged with the id).
 */
export function encodeArgs(args: unknown): { json: string; channels: Map<number, Channel<unknown>> } {
  const channels = new Map<number, Channel<unknown>>();
  const plain: Record<string, unknown> = {};
  if (args && typeof args === "object") {
    for (const [k, v] of Object.entries(args as Record<string, unknown>)) {
      if (v instanceof Channel) {
        const id = nextChannel++;
        channels.set(id, v as Channel<unknown>);
        plain[k] = { $channel: id };
      } else {
        plain[k] = v;
      }
    }
  }
  return { json: JSON.stringify(plain), channels };
}

/** This machine's own global settings (for desktop SSH configurations even in a remote window). */
export function localGlobalSettings(): Promise<Settings> {
  return isTauri() ? invokeLocal<Settings>("settings_get_global") : commands.settingsGetGlobal();
}

/** Where the connection in progress is, and to which location (`null`: none). */
export const useRemoteProgress = create<{ progress: RemoteProgress | null; location: string | null }>(() => ({
  progress: null,
  location: null,
}));

const REMOTE_STAGE_LABELS: Record<RemoteStage, string> = {
  connecting: "Connecting to the host…",
  container: "Starting the dev container…",
  checking: "Checking the IDE backend on the host…",
  downloading: "Downloading the IDE backend…",
  uploading: "Installing the IDE backend on the host…",
  starting: "Starting the IDE backend…",
  opening: "Opening the project…",
};

/** What the window is waiting for at each stage of connecting to a remote host. */
export function remoteStageLabel(stage: RemoteStage): string {
  return REMOTE_STAGE_LABELS[stage];
}

/** Cancels any in-flight remote connection in this window. */
export function cancelRemoteConnect(): void {
  const { location } = useRemoteProgress.getState();
  if (!location) return;
  useRemoteProgress.setState({ progress: null, location: null });
  useProject.setState((s) => (s.openingPath === location || s.opening ? { opening: false, openingPath: null } : s));
}

/** Whether this window's project lives on another machine. */
export function isRemoteWindow(): boolean {
  return useRemote.getState().session !== null;
}

/** Remote development is not available in this build. */
export async function connectRemote(_target: RemoteTarget, _path: string): Promise<never> {
  throw new Error("Remote development is not available in this build");
}

// ---------------------------------------------------------------------------
// Remote project locations: `ssh://<configuration id>/<absolute path>`,
// `wsl://<distribution>/<absolute path>` or `devcontainer://<local folder>[:<config>]/<container path>`,
// what the session and the recent projects remember for a remote window.

const SCHEMES = { ssh: "ssh://", wsl: "wsl://", devContainer: "devcontainer://" } as const;

const REMOTE_KIND_LABEL: Record<RemoteTarget["kind"], string> = {
  ssh: "SSH",
  wsl: "WSL",
  devContainer: "Dev Container",
};

/** Project name for a local path or remote location (`ssh://…`, `wsl://…`, `devcontainer://…`). */
export function openingDisplayName(path: string): string {
  const parsed = parseRemoteLocation(path);
  const raw = (parsed ? parsed.path : path).replace(/\/+$/, "");
  return basename(raw) || raw || path;
}

/** Human-readable path for a local folder or remote location. */
export function openingDisplayPath(path: string): string {
  const parsed = parseRemoteLocation(path);
  if (!parsed) return path;
  const host =
    recentRemotes().find((x) => sameTarget(x.target, parsed.target) && x.path === parsed.path)?.host ||
    targetName(parsed.target);
  return `${REMOTE_KIND_LABEL[parsed.target.kind]}: ${host} — ${parsed.path}`;
}

/** The SSH configuration id, the WSL distribution name or the dev container's local folder. */
export function targetName(target: RemoteTarget): string {
  if (target.kind === "ssh") return target.config;
  if (target.kind === "wsl") return target.distro;
  return target.folder;
}

export function sameTarget(a: RemoteTarget, b: RemoteTarget): boolean {
  return (
    a.kind === b.kind &&
    targetName(a) === targetName(b) &&
    (a.kind !== "devContainer" || b.kind !== "devContainer" || a.config === b.config)
  );
}

export function remoteLocation(target: RemoteTarget, path: string): string {
  const config = target.kind === "devContainer" && target.config ? `:${encodeURIComponent(target.config)}` : "";
  return `${SCHEMES[target.kind]}${encodeURIComponent(targetName(target))}${config}${path.startsWith("/") ? "" : "/"}${path}`;
}

export function parseRemoteLocation(location: string): { target: RemoteTarget; path: string } | null {
  const kind = (Object.keys(SCHEMES) as (keyof typeof SCHEMES)[]).find((k) => location.startsWith(SCHEMES[k]));
  if (!kind) return null;
  const rest = location.slice(SCHEMES[kind].length);
  const slash = rest.indexOf("/");
  if (slash <= 0) return null;
  const authority = rest.slice(0, slash);
  const colon = kind === "devContainer" ? authority.indexOf(":") : -1;
  const name = decodeURIComponent(colon < 0 ? authority : authority.slice(0, colon));
  const config = colon < 0 ? "" : decodeURIComponent(authority.slice(colon + 1));
  const target: RemoteTarget =
    kind === "ssh" ? { kind, config: name } : kind === "wsl" ? { kind, distro: name } : { kind, folder: name, config };
  return { target, path: rest.slice(slash) };
}

/** The location of this window's project: remote, else its local root. */
export function projectLocation(root: string | null | undefined): string | null {
  if (!root) return null;
  const session = useRemote.getState().session;
  return session && session.root === root ? remoteLocation(session.target, root) : root;
}

export interface RecentRemote {
  target: RemoteTarget;
  path: string;
  name: string;
  /** `user@host:port` when it was opened. */
  host: string;
  openedAtMs: number;
}

const RECENT_KEY = "openidea.remote.recent";

/** An entry as stored: before WSL it carried `sshConfig` instead of `target`. */
function normalize(entry: RecentRemote & { sshConfig?: string }): RecentRemote | null {
  if (!entry || !entry.path) return null;
  const target = entry.target ?? (entry.sshConfig ? { kind: "ssh" as const, config: entry.sshConfig } : null);
  return target ? { ...entry, target } : null;
}

export function recentRemotes(): RecentRemote[] {
  try {
    const list = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]") as unknown;
    return Array.isArray(list) ? list.map(normalize).filter((r): r is RecentRemote => r !== null) : [];
  } catch {
    return [];
  }
}
