import { beforeEach, describe, expect, it, vi } from "vitest";

const openDialog = vi.fn();
const importJetBrainsSettings = vi.fn();
const notify = vi.fn();
const importRecent = vi.fn();
const loadRecent = vi.fn();

vi.mock("@/platform/ipc", async (original) => ({
  ...(await original<typeof import("@/platform/ipc")>()),
  call: <T,>(result: Promise<T>) => result,
  commands: {
    recentImportJetbrains: (path: string, dryRun: boolean) => importRecent(path, dryRun),
  },
}));
vi.mock("@/platform/dialog", () => ({ open: (...a: unknown[]) => openDialog(...a) }));
vi.mock("../jetbrainsSettings", async (original) => ({
  ...(await original<typeof import("../jetbrainsSettings")>()),
  importJetBrainsSettings: (path: string) => importJetBrainsSettings(path),
}));
vi.mock("@/features/welcome/recent", () => ({ loadRecent: () => loadRecent() }));
vi.mock("@/workbench/contributions", async (original) => ({
  ...(await original<typeof import("@/workbench/contributions")>()),
  notifications: () => ({ notify }),
}));

const { importFromJetBrainsIde, importJetBrainsRecentProjects } = await import("../projectActions");

const ideaPath = "/Users/me/Library/Application Support/JetBrains/IntelliJIdea2025.2";

beforeEach(() => {
  vi.clearAllMocks();
});

describe("Manage IDE Settings › Import Settings from JetBrains IDE…", () => {
  it("imports the folder of the IDE chosen in the folder picker", async () => {
    openDialog.mockResolvedValue(ideaPath);
    await importFromJetBrainsIde();
    expect(openDialog).toHaveBeenCalledWith({
      title: "Import Settings from JetBrains IDE",
      directory: true,
      multiple: false,
    });
    expect(importJetBrainsSettings).toHaveBeenCalledExactlyOnceWith(ideaPath);
  });

  it("imports nothing when the folder picker is cancelled", async () => {
    openDialog.mockResolvedValue(null);
    await importFromJetBrainsIde();
    expect(importJetBrainsSettings).not.toHaveBeenCalled();
    expect(notify).not.toHaveBeenCalled();
  });

  it("reports a failure to pick or read the folder", async () => {
    openDialog.mockRejectedValue(new Error("denied"));
    await importFromJetBrainsIde();
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ level: "error", title: "Cannot import settings" }));
  });
});

describe("Import Recent Projects from JetBrains IDE…", () => {
  it("merges the chosen IDE's recent projects, refreshes the list and says what it did", async () => {
    openDialog.mockResolvedValue(ideaPath);
    importRecent.mockResolvedValue({ imported: 3, missing: 2, groups: 1 });
    await importJetBrainsRecentProjects();
    expect(openDialog).toHaveBeenCalledWith({
      title: "Import Recent Projects from JetBrains IDE",
      directory: true,
      multiple: false,
    });
    expect(importRecent).toHaveBeenCalledExactlyOnceWith(ideaPath, false);
    expect(loadRecent).toHaveBeenCalled();
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        level: "info",
        title: "Recent projects imported",
        body: "Imported 3 recent projects and 1 project groups, skipped 2 whose folder is missing.",
      }),
    );
  });

  it("warns when there is nothing new", async () => {
    openDialog.mockResolvedValue(ideaPath);
    importRecent.mockResolvedValue({ imported: 0, missing: 1, groups: 0 });
    await importJetBrainsRecentProjects();
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ level: "warning", title: "No new recent projects to import" }),
    );
  });

  it("reports a failure", async () => {
    openDialog.mockResolvedValue(ideaPath);
    importRecent.mockRejectedValue(new Error("denied"));
    await importJetBrainsRecentProjects();
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({ level: "error", title: "Cannot import recent projects" }),
    );
  });
});
