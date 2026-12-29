import { Channel } from "@tauri-apps/api/core";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import * as ipc from "./ipc";
import { encodeArgs, forgetRemote, recentRemotes, rememberRemote } from "./remote";

describe("remote invoke", () => {
  beforeAll(() => {
    let next = 1;
    Object.assign(window, { __TAURI_INTERNALS__: { transformCallback: () => next++ } });
  });

  it("replaces channels with ids and keeps the rest", () => {
    const events = new Channel<unknown>();
    const { json, channels } = encodeArgs({ path: "/a", requestId: 3, onEvent: events });
    const parsed = JSON.parse(json) as { path: string; requestId: number; onEvent: { $channel: number } };
    expect(parsed.path).toBe("/a");
    expect(parsed.requestId).toBe(3);
    expect(channels.get(parsed.onEvent.$channel)).toBe(events);
  });

  it("encodes no arguments as an empty object", () => {
    expect(encodeArgs(undefined).json).toBe("{}");
  });
});

describe("recent remote projects", () => {
  const target = { kind: "ssh", config: "box" } as const;
  const entry = { target, path: "/srv/app", name: "app", host: "dev@box:22", openedAtMs: 10 };
  const flush = async () => {
    await Promise.resolve();
    await Promise.resolve();
  };
  afterEach(() => {
    localStorage.clear();
    vi.restoreAllMocks();
  });

  it("keeps the newest first and forgets one location", () => {
    const other = { ...entry, target: { kind: "ssh", config: "other" } as const, path: "/srv/lib", openedAtMs: 5 };
    rememberRemote(entry);
    rememberRemote(other);
    rememberRemote({ ...entry, openedAtMs: 20 });
    expect(recentRemotes().map((r) => [r.path, r.openedAtMs])).toEqual([
      ["/srv/app", 20],
      ["/srv/lib", 5],
    ]);
    forgetRemote(target, "/srv/app");
    expect(recentRemotes().map((r) => r.path)).toEqual(["/srv/lib"]);
  });

  it("hands the stored remote list to File › Open Recent on each change", async () => {
    vi.spyOn(ipc, "isTauri").mockReturnValue(true);
    const setRemoteRecent = vi.spyOn(ipc.commands, "menuSetRemoteRecent").mockResolvedValue();
    rememberRemote(entry);
    await flush();
    expect(setRemoteRecent).toHaveBeenCalledExactlyOnceWith([
      { location: "ssh://box/srv/app", name: "app", detail: "dev@box:22:/srv/app", openedAtMs: 10 },
    ]);
    setRemoteRecent.mockClear();
    forgetRemote(target, "/srv/app");
    await flush();
    expect(setRemoteRecent).toHaveBeenCalledExactlyOnceWith([]);
  });

  it("does not call the menu outside the desktop app", async () => {
    vi.spyOn(ipc, "isTauri").mockReturnValue(false);
    const setRemoteRecent = vi.spyOn(ipc.commands, "menuSetRemoteRecent").mockResolvedValue();
    rememberRemote(entry);
    await flush();
    expect(setRemoteRecent).not.toHaveBeenCalled();
  });
});
