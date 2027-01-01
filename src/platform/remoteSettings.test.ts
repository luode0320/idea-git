import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CLIENT_SETTINGS_KEYS } from "./clientSettings";
import { call, commands } from "./ipc";
import { loadSettings, useProject } from "./project";
import { connectRemote, disableRemote, enableRemote, remoteRouting } from "./remote";

const local = {
  keymap: "my-map",
  keymapOverrides: { "editor.copy": ["Meta+J"] },
  appearance: { locale: "zh", theme: "dark" },
  editor: { fontSize: 19, tabSize: 8 },
  terminal: { fontSize: 18, shellPath: "/local" },
};
const remote = {
  keymap: "intellij-linux",
  keymapOverrides: {},
  appearance: { locale: "en", theme: "light" },
  editor: { fontSize: 13, tabSize: 2 },
  terminal: { fontSize: 13, shellPath: "/remote" },
};
const served = new Set([
  "settings_get",
  "settings_get_global",
  "settings_set",
  "project_current",
  "project_rename",
  "workspace_update",
]);
let invoke: ReturnType<typeof vi.fn>;

function remoteResult(args: unknown): string {
  const cmd = (args as { cmd?: string } | undefined)?.cmd;
  if (cmd === "project_current" || cmd === "project_rename" || cmd === "workspace_update")
    return JSON.stringify({ root: "/remote", name: "remote", settings: remote });
  return JSON.stringify(remote);
}

beforeEach(() => {
  invoke = vi.fn(async (cmd: string, args?: unknown) => (cmd === "remote_invoke" ? remoteResult(args) : local));
  Object.assign(window, { __TAURI_INTERNALS__: { invoke, transformCallback: () => 1 } });
  useProject.setState({ project: null, settings: null, opening: false, openingPath: null });
  enableRemote({
    target: { kind: "ssh", config: "test" },
    root: "/remote",
    host: "test",
    os: "linux",
    commands: [...served],
  });
});

afterEach(() => {
  disableRemote();
  useProject.setState({ project: null, settings: null, opening: false, openingPath: null });
  localStorage.clear();
});

describe("remote client settings", () => {
  it("rejects unsupported pull replay without invoking the local backend", async () => {
    await expect(call(commands.vcsPullReplayState("/remote"))).rejects.toThrow(
      "The remote host does not support pull replay",
    );
    expect(invoke).not.toHaveBeenCalled();
  });

  it.each([...CLIENT_SETTINGS_KEYS, "appearance.locale", "customKeymaps.mine", "keymapOverrides.editor.copy"])(
    "keeps %s writes local in either scope",
    (key) => {
      for (const scope of ["global", "project"])
        expect(remoteRouting("settings_set", { scope, key, value: "null" }, served)).toBe("local");
    },
  );

  it.each(["editor.tabSize", "terminal.shellPath", "languages.python.interpreter"])(
    "keeps routing for host setting %s",
    (key) => {
      expect(remoteRouting("settings_set", { scope: "project", key }, served)).toBe("remote");
      expect(remoteRouting("settings_set", { scope: "global", key }, served)).toBe("both");
    },
  );

  it("keeps the local language and preferences when loading remote settings", async () => {
    await loadSettings();
    expect(useProject.getState().settings).toMatchObject({
      keymap: "my-map",
      appearance: { locale: "zh", theme: "dark" },
      editor: { fontSize: 19, tabSize: 2 },
      terminal: { fontSize: 18, shellPath: "/remote" },
    });
    expect(invoke).toHaveBeenCalledWith("settings_get_global", {}, undefined);
  });

  it("merges local client settings before publishing a newly connected SSH project", async () => {
    disableRemote();
    invoke.mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === "remote_connect") {
        return {
          target: { kind: "ssh", config: "test" },
          root: "/remote",
          host: "test",
          os: "linux",
          commands: [...served],
          project: { root: "/remote", name: "remote", displayName: "remote", settings: remote },
        };
      }
      return cmd === "remote_invoke" ? remoteResult(args) : local;
    });
    await connectRemote({ kind: "ssh", config: "test" }, "/remote");
    expect(useProject.getState().settings).toMatchObject({
      keymap: "my-map",
      appearance: { locale: "zh", theme: "dark" },
      editor: { fontSize: 19, tabSize: 2 },
    });
  });

  it("overlays project snapshots used by trust checks and settings windows", async () => {
    const expected = {
      keymap: "my-map",
      appearance: { locale: "zh" },
      editor: { fontSize: 19, tabSize: 2 },
    };
    expect((await commands.projectCurrent())?.settings).toMatchObject(expected);
    expect((await call(commands.projectRename("renamed"))).settings).toMatchObject(expected);
    expect((await call(commands.workspaceUpdate("ws", ["/remote"]))).settings).toMatchObject(expected);
  });

  it("keeps local language in the global settings snapshot", async () => {
    expect(await commands.settingsGetGlobal()).toMatchObject({
      keymap: "my-map",
      appearance: { locale: "zh" },
      editor: { fontSize: 19, tabSize: 2 },
    });
  });

  it("writes a client preference only to local global settings and returns merged settings", async () => {
    const settings = await call(commands.settingsSet("project", "appearance.locale", '"zh"'));
    expect(invoke).toHaveBeenCalledWith(
      "settings_set",
      { scope: "global", key: "appearance.locale", value: '"zh"' },
      undefined,
    );
    expect(
      invoke.mock.calls.filter(
        ([cmd, args]) => cmd === "remote_invoke" && (args as { cmd?: string } | undefined)?.cmd === "settings_set",
      ),
    ).toHaveLength(0);
    expect(settings).toMatchObject({ keymap: "my-map", appearance: { locale: "zh" }, editor: { tabSize: 2 } });
  });

  it("keeps client preferences after a remote tooling write", async () => {
    const settings = await call(commands.settingsSet("project", "editor.tabSize", "2"));
    expect(settings).toMatchObject({
      keymap: "my-map",
      appearance: { locale: "zh" },
      editor: { fontSize: 19, tabSize: 2 },
    });
  });

  it("keeps a switched keymap after reloading settings in a remote window", async () => {
    let localSettings = { ...local, keymap: "intellij-windows" };
    invoke.mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === "settings_set") {
        const setting = args as { key: string; value: string };
        if (setting.key === "keymap") localSettings = { ...localSettings, keymap: JSON.parse(setting.value) };
        return localSettings;
      }
      return cmd === "remote_invoke" ? remoteResult(args) : localSettings;
    });
    const settings = await call(commands.settingsSet("global", "keymap", JSON.stringify("vscode-windows")));
    useProject.setState({ settings });
    expect(settings.keymap).toBe("vscode-windows");
    await loadSettings();
    expect(useProject.getState().settings?.keymap).toBe("vscode-windows");
  });

  it("does not inherit remote UI values when a local client field is absent", async () => {
    invoke.mockImplementation(async (cmd: string) => (cmd === "remote_invoke" ? JSON.stringify(remote) : {}));
    await loadSettings();
    expect(useProject.getState().settings?.keymap).toBeUndefined();
    expect(useProject.getState().settings?.editor?.tabSize).toBe(2);
  });

  it("leaves local windows unchanged", async () => {
    disableRemote();
    await loadSettings();
    expect(useProject.getState().settings).toEqual(local);
    expect(invoke).toHaveBeenCalledTimes(1);
  });
});
