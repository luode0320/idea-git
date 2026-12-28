/**
 * Remote Development dialog: picks an SSH configuration and a remote folder,
 * then opens the project there (in this window or a new one).
 */
import { useEffect, useState } from "react";
import { create } from "zustand";
import { call, commands, isCancelled, type RemoteEntry, type SshConfiguration } from "@/platform/ipc";
import { localGlobalSettings } from "@/platform/remote";
import { openRemoteProject } from "@/workbench/projectWindow";
import { Dialog, IconButton, Input, Select, T } from "@/ui";
import styles from "./RemoteDev.module.css";

const useConnect = create<{ open: boolean }>(() => ({ open: false }));

export function showConnect() {
  useConnect.setState({ open: true });
}

export function closeConnectDialog() {
  useConnect.setState({ open: false });
}

/** Parent folder of a POSIX remote path. */
function remoteParent(path: string): string {
  const trimmed = path.replace(/\/+$/, "");
  if (!trimmed || trimmed === "~" || trimmed === "/") return "/";
  const slash = trimmed.lastIndexOf("/");
  return slash <= 0 ? "/" : trimmed.slice(0, slash);
}

export function ConnectHost() {
  const open = useConnect((s) => s.open);
  const [configs, setConfigs] = useState<SshConfiguration[]>([]);
  const [config, setConfig] = useState<string | null>(null);
  const [path, setPath] = useState("~");
  const [entries, setEntries] = useState<RemoteEntry[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!open) return;
    let live = true;
    void localGlobalSettings()
      .then((settings) => {
        if (!live) return;
        const next = settings.ssh?.configs ?? [];
        setConfigs(next);
        setConfig((current) => current ?? next[0]?.id ?? null);
      })
      .catch((e: unknown) => live && setError(e instanceof Error ? e.message : String(e)));
    return () => {
      live = false;
    };
  }, [open]);

  const browse = async (target: string) => {
    if (!config) return;
    setBusy(true);
    setError(null);
    try {
      const list = await call(commands.remoteBootstrapList(config, target));
      setEntries(list);
      setPath(target === "~" ? "~" : target);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const connect = async () => {
    if (!config) return;
    setBusy(true);
    setError(null);
    try {
      const opened = await openRemoteProject({ kind: "ssh", config }, path);
      if (opened) closeConnectDialog();
    } catch (e) {
      if (!isCancelled(e)) setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const options = configs.flatMap((c) => (c.id ? [{ value: c.id, label: c.name || c.host || c.id }] : []));

  return (
    <Dialog
      open={open}
      width={640}
      title="Remote Development"
      onClose={closeConnectDialog}
      buttons={[
        { label: "Cancel", role: "cancel" },
        { label: "Connect", role: "default", disabled: busy || !config, onClick: () => void connect() },
      ]}
    >
      <div className={styles.connect}>
        <div className={styles.row}>
          <span className={styles.label}>
            <T>SSH configuration</T>
          </span>
          <Select
            value={config}
            options={options}
            onChange={setConfig}
            aria-label="SSH configuration"
            placeholder="No SSH configurations"
            disabled={busy || configs.length === 0}
          />
        </div>
        <div className={styles.row}>
          <span className={styles.label}>
            <T>Remote path</T>
          </span>
          <Input
            className={styles.path}
            value={path}
            mono
            placeholder="~/project"
            onChange={(e) => setPath(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void browse(path)}
          />
          <button type="button" className={styles.browse} disabled={busy || !config} onClick={() => void browse(path)}>
            <T>Browse…</T>
          </button>
        </div>
        {path && path !== "~" && (
          <div className={styles.entries}>
            <button
              type="button"
              className={styles.entry}
              disabled={busy}
              aria-label="Parent folder"
              onClick={() => void browse(remoteParent(path))}
            >
              ..
            </button>
            {entries.map((entry) => (
              <div key={entry.path} className={styles.entry}>
                <IconButton
                  icon="folder"
                  size="small"
                  aria-label={entry.name}
                  disabled={!entry.isDir || busy}
                  onClick={() => void browse(entry.path)}
                />
                <span>{entry.name}</span>
              </div>
            ))}
          </div>
        )}
        {configs.length === 0 && (
          <p className={styles.error}>
            <T>No SSH configurations. Add one in Settings › Tools › SSH Configurations.</T>
          </p>
        )}
        {error && <p className={styles.error}>{error}</p>}
      </div>
    </Dialog>
  );
}
