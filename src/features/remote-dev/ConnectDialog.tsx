/**
 * Remote Development dialog: picks an SSH configuration and a remote folder,
 * then opens the project there (in this window or a new one).
 */
import { useEffect, useId, useState } from "react";
import { create } from "zustand";
import { call, commands, isCancelled, type RemoteEntry, type SshConfiguration } from "@/platform/ipc";
import { localGlobalSettings } from "@/platform/remote";
import { VerbatimTextContext } from "@/platform/i18n";
import { openRemoteProject } from "@/workbench/projectWindow";
import { Button, Dialog, Input, Select, T } from "@/ui";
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
  const pathId = useId();
  const [configs, setConfigs] = useState<SshConfiguration[]>([]);
  const [config, setConfig] = useState<string | null>(null);
  const [path, setPath] = useState("~");
  const [entries, setEntries] = useState<RemoteEntry[]>([]);
  const [browsed, setBrowsed] = useState(false);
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
        setConfig((current) => (current && next.some((c) => c.id === current) ? current : (next[0]?.id ?? null)));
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
      setBrowsed(true);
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

  // 配置名由用户填写，按原文显示，避免与界面文案同名的配置被翻译。
  const options = configs.flatMap((c) =>
    c.id ? [{ value: c.id, label: c.name || c.host || c.id, verbatim: true }] : [],
  );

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
      <div className={styles.fields}>
        <span className={styles.label}>
          <T>SSH configuration</T>
        </span>
        <div className={styles.control}>
          <Select
            className={styles.select}
            value={config}
            options={options}
            onChange={setConfig}
            aria-label="SSH configuration"
            placeholder="No SSH configurations"
            disabled={busy || configs.length === 0}
          />
          {configs.length === 0 && (
            <p className={styles.hint}>
              <T>No SSH configurations. Add one in Settings › Tools › SSH Configurations.</T>
            </p>
          )}
        </div>
        <label className={styles.label} htmlFor={pathId}>
          <T>Remote path</T>
        </label>
        <div className={styles.control}>
          <Input
            id={pathId}
            className={styles.path}
            value={path}
            mono
            placeholder="~/project"
            onChange={(e) => setPath(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && void browse(path)}
          />
          <Button size="normal" disabled={busy || !config} onClick={() => void browse(path)}>
            <T>Browse…</T>
          </Button>
        </div>
        {browsed && (
          <div className={styles.entries}>
            <Button
              variant="ghost"
              className={styles.entry}
              disabled={busy}
              onClick={() => void browse(remoteParent(path))}
            >
              <T>Parent folder</T>
            </Button>
            {entries.map((entry) => (
              // 远端目录名按原文显示，不能被界面文案目录翻译（例如 local 译成「本地」）。
              <VerbatimTextContext.Provider key={entry.path} value={true}>
                <Button
                  variant="ghost"
                  className={styles.entry}
                  icon={entry.isDir ? "folder" : undefined}
                  disabled={!entry.isDir || busy}
                  title={entry.name}
                  onClick={() => void browse(entry.path)}
                >
                  {entry.name}
                </Button>
              </VerbatimTextContext.Provider>
            ))}
          </div>
        )}
        {error && (
          <p className={styles.error} role="alert">
            {error}
          </p>
        )}
      </div>
    </Dialog>
  );
}
