import { beforeEach, describe, expect, it, vi } from "vitest";
import userEvent from "@testing-library/user-event";
import { createRef } from "react";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import type { OpenProject, RecentProject, RecentProjectGroup } from "@/platform/ipc";

let open: OpenProject[] = [];
let recent: RecentProject[] = [];
let groups: RecentProjectGroup[] = [];

let refreshPhoneProjects: (() => void) | undefined;
vi.mock("@/phone/project", () => ({
  onPhoneProjectsChanged: (refresh: () => void) => {
    refreshPhoneProjects = refresh;
    return () => {
      refreshPhoneProjects = undefined;
    };
  },
}));

vi.mock("@/phone/route", () => ({
  phoneServes: () => true,
  phoneLink: async () => null,
}));

const openRecent = vi.fn();
vi.mock("./recent", async (importOriginal) => {
  const real = await importOriginal<typeof import("./recent")>();
  return { ...real, openRecent: (...a: unknown[]) => openRecent(...a) };
});

vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => true,
    commands: {
      ...real.commands,
      recentProjects: async () => recent,
      recentProjectGroups: async () => groups,
      windowOpenProjects: async () => ({ status: "ok", data: open }),
    },
  };
});
vi.mock("@tauri-apps/api/path", () => ({ homeDir: async () => "/Users/me" }));

import { ProjectPopup } from "./ProjectPopup";

const project = (name: string, at: number): RecentProject => ({
  path: `/w/${name}`,
  name,
  openedAtMs: at,
  branch: null,
});

beforeEach(() => {
  openRecent.mockClear();
});

describe("ProjectPopup", () => {
  it("refreshes an open phone picker when the desktop opens a project", async () => {
    vi.stubEnv("VITE_OPENIDEA_PHONE", "1");
    open = [];
    recent = [project("local", 1)];
    const anchor = createRef<HTMLButtonElement>();
    const view = render(
      <>
        <button ref={anchor} />
        <ProjectPopup anchor={anchor} onClose={() => {}} />
      </>,
    );
    try {
      await screen.findByText("local");
      open = [{ name: "tauri", root: "/w/tauri", current: false, remote: null } as OpenProject];
      recent = [...recent, project("tauri", 2)];
      await act(async () => refreshPhoneProjects?.());
      await screen.findByText("Open Projects");
      expect(screen.getAllByText("tauri")).toHaveLength(1);
      const user = userEvent.setup();
      const list = screen.getByRole("listbox");
      list.focus();
      await user.tab();
      expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close Project" }));
      await user.tab({ shift: true });
      expect(document.activeElement).toBe(list);
      open = [];
      await act(async () => refreshPhoneProjects?.());
      expect(screen.queryByText("Open Projects")).toBeNull();
      fireEvent.click(await screen.findByText("tauri"));
      expect(openRecent).toHaveBeenCalledWith(recent[1], null);
    } finally {
      view.unmount();
      vi.unstubAllEnvs();
    }
  });

  it("lists recent projects in recency order regardless of Welcome groups", async () => {
    open = [{ name: "current", root: "/w/current", current: true, remote: null } as OpenProject];
    recent = [project("current", 9), project("example-web", 5), project("loose", 4), project("example-api", 3)];
    groups = [
      { name: "Frontend", paths: ["/w/example-web"], expanded: true },
      { name: "Backend", paths: ["/w/example-api", "/w/current"], expanded: false },
    ];
    const anchor = createRef<HTMLButtonElement>();
    render(
      <>
        <button ref={anchor} />
        <ProjectPopup anchor={anchor} onClose={() => {}} />
      </>,
    );
    await screen.findByText("Open Projects");
    await screen.findByText("Recent Projects");
    const text = screen.getByRole("listbox").textContent ?? "";
    const order = ["Recent Projects", "example-web", "loose", "example-api"];
    expect(order.map((t) => text.indexOf(t))).toEqual([...order.map((t) => text.indexOf(t))].sort((a, b) => a - b));
    expect(order.every((t) => text.includes(t))).toBe(true);
    // The open project stays under Open Projects only.
    expect(within(screen.getByRole("listbox")).getAllByText("current")).toHaveLength(1);
    expect(text).not.toContain("Frontend");
    expect(text).not.toContain("Backend");
  });

  it("opens a recent project in a new window with Shift or Ctrl, in this one with Alt", async () => {
    open = [{ name: "current", root: "/w/current", current: true, remote: null } as OpenProject];
    groups = [];
    recent = [project("current", 9), project("example-web", 5)];
    const anchor = createRef<HTMLButtonElement>();
    render(
      <>
        <button ref={anchor} />
        <ProjectPopup anchor={anchor} onClose={() => {}} />
      </>,
    );
    await screen.findByText("Recent Projects");
    const row = within(screen.getByRole("listbox")).getByText("example-web").closest('[role="option"]')!;
    const exampleWeb = expect.objectContaining({ path: "/w/example-web" });
    fireEvent.click(row, { shiftKey: true });
    expect(openRecent).toHaveBeenLastCalledWith(exampleWeb, "new");
    fireEvent.click(row, { ctrlKey: true });
    expect(openRecent).toHaveBeenLastCalledWith(exampleWeb, "new");
    fireEvent.click(row, { altKey: true });
    expect(openRecent).toHaveBeenLastCalledWith(exampleWeb, "same");
    // A plain click follows "Open project in".
    fireEvent.click(row);
    expect(openRecent).toHaveBeenLastCalledWith(exampleWeb, null);
  });

  it("gives the selected recent project the same choice with Enter", async () => {
    open = [{ name: "current", root: "/w/current", current: true, remote: null } as OpenProject];
    groups = [];
    recent = [project("current", 9), project("example-web", 5)];
    const anchor = createRef<HTMLButtonElement>();
    render(
      <>
        <button ref={anchor} />
        <ProjectPopup anchor={anchor} onClose={() => {}} />
      </>,
    );
    await screen.findByText("Recent Projects");
    const list = screen.getByRole("listbox");
    fireEvent.mouseMove(within(list).getByText("example-web").closest('[role="option"]')!);
    const exampleWeb = expect.objectContaining({ path: "/w/example-web" });
    fireEvent.keyDown(list, { key: "Enter", ctrlKey: true });
    expect(openRecent).toHaveBeenLastCalledWith(exampleWeb, "new");
    fireEvent.keyDown(list, { key: "Enter", altKey: true });
    expect(openRecent).toHaveBeenLastCalledWith(exampleWeb, "same");
    fireEvent.keyDown(list, { key: "Enter" });
    expect(openRecent).toHaveBeenLastCalledWith(exampleWeb, null);
  });

  it("keeps projects in a flat recency-ordered list", async () => {
    open = [{ name: "openidea_all", root: "/Users/me/git/openidea_all", current: true, remote: null } as OpenProject];
    groups = [];
    recent = [
      { path: "/Users/me/git/openidea_all", name: "openidea_all", openedAtMs: 90, branch: null },
      { path: "/Users/me/git/gocommon", name: "gocommon", openedAtMs: 80, branch: "main" },
      { path: "/Users/me/git/superpowers", name: "superpowers", openedAtMs: 50, branch: null },
    ];
    const anchor = createRef<HTMLButtonElement>();
    render(
      <>
        <button ref={anchor} />
        <ProjectPopup anchor={anchor} onClose={() => {}} />
      </>,
    );
    await screen.findByText("Recent Projects");
    const list = screen.getByRole("listbox");
    const text = list.textContent ?? "";
    const order = ["Open Projects", "Recent Projects", "~/git/gocommon", "~/git/superpowers"];
    expect(order.every((t) => text.includes(t))).toBe(true);
    expect(order.map((t) => text.indexOf(t))).toEqual([...order.map((t) => text.indexOf(t))].sort((a, b) => a - b));
  });
});
