/**
 * Remote project locations, connection and state.
 *
 * In a remote window the commands the remote server answers are routed to it
 * through `remote_invoke` instead of running locally.
 */
import { Channel } from "@tauri-apps/api/core";
import { create } from "zustand";
import { invokeLocal, setInvokeRoute, type InvokeRoute } from "./tauriCore";
import {
  call,
  commands,
  IpcError,
  isTauri,
  type RemoteProgress,
  type RemoteProject,
  type RemoteSession,
  type Settings,
} from "./ipc";
import { isClientSetting, overlayClientSettings } from "./clientSettings";
import { confirmProjectTrust } from "./projectTrust";
import { tx } from "./i18n";
import { basename, useProject } from "./project";

export type { RemoteProgress, RemoteProject, RemoteSession };

export type RemoteTarget =
  | { kind: "ssh"; config: string }
  | { kind: "wsl"; distro: string }
  | { kind: "devContainer"; folder: string; config: string };

export interface ChannelFrame {
  id: number;
  data: string;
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

async function remoteInvoke(cmd: string, args?: unknown): Promise<unknown> {
  const { json, channels } = encodeArgs(args);
  const onChannel = new Channel<ChannelFrame>();
  onChannel.onmessage = (frame) => channels.get(frame.id)?.onmessage(JSON.parse(frame.data));
  const result = await invokeLocal<string>("remote_invoke", { cmd, args: json, onChannel });
  return JSON.parse(result);
}

/** This machine's own global settings (for desktop SSH configurations even in a remote window). */
export function localGlobalSettings(): Promise<Settings> {
  return isTauri() ? invokeLocal<Settings>("settings_get_global") : commands.settingsGetGlobal();
}

let routed = new Set<string>();

/**
 * Where a command of a remote window runs. Local always: opening a project (a
 * local folder; leaving the remote one) and closing it (that drops the
 * connection, not the backend). Client UI settings stay local.
 */
export function remoteRouting(cmd: string, args: unknown, served: ReadonlySet<string>) {
  const key = (args as { key?: string } | undefined)?.key ?? "";
  if (cmd === "settings_set" && (key === "remoteDevelopment" || key.startsWith("remoteDevelopment."))) return "remote";
  if (cmd === "system_font_families") return "local";
  if (cmd === "settings_set" && isClientSetting(key)) return "local";
  if (!served.has(cmd) || cmd === "open_project" || cmd === "close_project") return "local";
  if (cmd === "settings_set" && (args as { scope?: string } | undefined)?.scope === "global") return "both";
  return "remote";
}

/** 所有返回有效设置的结果都经过同一层客户端设置覆盖，包括设置写入与项目快照。 */
async function clientSettings<T extends Settings>(settings: T): Promise<T> {
  return overlayClientSettings(settings, await invokeLocal<Settings>("settings_get_global"));
}

const route: InvokeRoute = (cmd, args, options) => {
  if (cmd === "open_project" || cmd === "light_edit_open") {
    return invokeLocal(cmd, args, options).then((result) => {
      disableRemote();
      return result;
    });
  }
  // 重放命令只能操作远程仓库，旧主机不支持时绝不能回退到本机。
  if (cmd.startsWith("vcs_pull_replay_") && !routed.has(cmd)) {
    return Promise.reject(
      new Error(tx("The remote host does not support pull replay. Upgrade the host and reconnect.")),
    );
  }
  const destination = remoteRouting(cmd, args, routed);
  if (cmd === "settings_set") {
    const setting = args as { scope: string; key: string; value: string };
    return (async () => {
      if (isClientSetting(setting.key)) {
        await invokeLocal(cmd, { ...setting, scope: "global" }, options);
        return clientSettings((await remoteInvoke("settings_get")) as Settings);
      }
      if (destination === "local") return invokeLocal(cmd, args, options);
      if (destination === "both") await invokeLocal(cmd, args, options);
      return clientSettings((await remoteInvoke(cmd, args)) as Settings);
    })();
  }
  if (destination === "local") return null;
  return remoteInvoke(cmd, args).then(async (result) => {
    if (cmd === "settings_get" || cmd === "settings_get_global") return clientSettings(result as Settings);
    if ((cmd === "project_current" || cmd === "project_rename" || cmd === "workspace_update") && result) {
      const project = result as { settings: Settings };
      return { ...project, settings: await clientSettings(project.settings) };
    }
    return result;
  });
};

/** Routes `session.commands` to the server from now on. */
export function enableRemote(session: RemoteSession) {
  routed = new Set(session.commands);
  const takenOver = session.takenOver === true;
  setInvokeRoute(route);
  useRemote.setState({ session, lost: takenOver ? session.host : null, takenOver, reconnecting: false });
}

export function disableRemote() {
  routed = new Set();
  setInvokeRoute(null);
  useRemote.setState({ session: null, lost: null, takenOver: false, reconnecting: false });
}

export function isRemoteWindow(): boolean {
  return useRemote.getState().session !== null;
}

export function supportsRemoteCommand(command: string): boolean {
  const session = useRemote.getState().session;
  return !session || session.commands.includes(command);
}

/** Whether `path` is the project folder of this window's remote session. */
export function isRemoteRoot(path: string): boolean {
  return useRemote.getState().session?.root === path;
}

/** Where the connection in progress is, and to which location (`null`: none). */
export const useRemoteProgress = create<{ progress: RemoteProgress | null; location: string | null }>(() => ({
  progress: null,
  location: null,
}));

const REMOTE_STAGE_LABELS: Record<string, string> = {
  connecting: "Connecting to the host…",
  container: "Starting the dev container…",
  checking: "Checking the IDE backend on the host…",
  downloading: "Downloading the IDE backend…",
  uploading: "Installing the IDE backend on the host…",
  starting: "Starting the IDE backend…",
  opening: "Opening the project…",
};

/** What the window is waiting for at each stage of connecting to a remote host. */
export function remoteStageLabel(stage: string): string {
  return REMOTE_STAGE_LABELS[stage] ?? stage;
}

/** Cancels any in-flight remote connection in this window. */
export function cancelRemoteConnect(): void {
  const { location } = useRemoteProgress.getState();
  if (!location) return;
  useRemoteProgress.setState({ progress: null, location: null });
  useProject.setState((s) => (s.openingPath === location || s.opening ? { opening: false, openingPath: null } : s));
  if (isTauri()) void commands.remoteCancelConnect().catch(() => {});
}

/** Routes this window to the server `remoteConnect` answered with and shows its project. */
async function attachRemote(r: RemoteProject): Promise<void> {
  enableRemote({
    target: r.target,
    root: r.root,
    host: r.host,
    os: r.os,
    commands: r.commands,
    idlePolicy: r.idlePolicy,
  });
  try {
    await confirmProjectTrust(r.root);
  } catch (error) {
    await commands.closeProject().catch(() => {});
    disableRemote();
    throw error;
  }
  const current = await commands.projectCurrent().catch(() => null);
  if (current) r.project = current;
  r.project.settings = await clientSettings(r.project.settings);
  useProject.setState({ project: r.project, settings: r.project.settings });
  rememberRemote({
    target: r.target,
    path: r.root,
    name: r.project.displayName || r.project.name,
    host: r.host,
    openedAtMs: Date.now(),
  });
}

let connectAttempt = 0;

/**
 * Opens `path` of `target` (an SSH host) in this window.
 */
export async function connectRemote(target: RemoteTarget, path: string): Promise<RemoteProject> {
  const location = remoteLocation(target, path);
  useProject.setState({ opening: true, openingPath: location });
  const attempt = ++connectAttempt;
  const current = () => attempt === connectAttempt && useRemoteProgress.getState().location === location;
  const onProgress = new Channel<RemoteProgress>();
  onProgress.onmessage = (progress) => {
    if (current()) useRemoteProgress.setState({ progress });
  };
  useRemoteProgress.setState({ progress: { stage: "connecting", fraction: null }, location });
  try {
    const r = await call(commands.remoteConnect(target, path, false, onProgress));
    if (!current()) throw new IpcError({ kind: "cancelled", message: "Remote connection cancelled" });
    await attachRemote(r);
    return r;
  } finally {
    if (current()) {
      useProject.setState({ opening: false, openingPath: null });
      useRemoteProgress.setState({ progress: null, location: null });
    }
  }
}

export async function disconnectRemote(): Promise<void> {
  if (!isRemoteWindow()) return;
  await commands.closeProject();
  disableRemote();
  useProject.setState({ project: null });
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

/** Project name for a local path or remote location (`ssh://…`). */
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

const RECENT_KEY = "gitidea.remote.recent";
const RECENT_MAX = 20;

/** An entry as stored. */
function normalize(entry: RecentRemote): RecentRemote | null {
  if (!entry || !entry.path || !entry.target) return null;
  return entry;
}

export function recentRemotes(): RecentRemote[] {
  try {
    const list = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]") as unknown;
    return Array.isArray(list) ? list.map(normalize).filter((r): r is RecentRemote => r !== null) : [];
  } catch {
    return [];
  }
}

function saveRemotes(list: RecentRemote[]) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list.slice(0, RECENT_MAX)));
  } catch {
    /* storage unavailable */
  }
  syncRemoteRecentMenu();
}

/** Hands the recent remote projects to File › Open Recent, which lists them among the local ones. */
export function syncRemoteRecentMenu() {
  if (!isTauri()) return;
  const projects = recentRemotes().map((r) => ({
    location: remoteLocation(r.target, r.path),
    name: r.name,
    detail: `${r.host || targetName(r.target)}:${r.path}`,
    openedAtMs: r.openedAtMs,
  }));
  void Promise.resolve()
    .then(() => commands.menuSetRemoteRecent(projects))
    .catch(() => {});
}

const sameRemote = (a: Pick<RecentRemote, "target" | "path">, b: Pick<RecentRemote, "target" | "path">) =>
  sameTarget(a.target, b.target) && a.path === b.path;

export function rememberRemote(entry: RecentRemote) {
  saveRemotes([entry, ...recentRemotes().filter((r) => !sameRemote(r, entry))]);
}

export function forgetRemote(target: RemoteTarget, path: string) {
  saveRemotes(recentRemotes().filter((r) => !sameRemote(r, { target, path })));
}
