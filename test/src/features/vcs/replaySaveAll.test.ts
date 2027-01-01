import { beforeEach, expect, it, vi } from "vitest";
const m = vi.hoisted(() => ({ save: vi.fn(), diff: vi.fn(), flush: vi.fn() }));
vi.mock("@/workbench/contributions", async (load) => ({
  ...(await load<typeof import("@/workbench/contributions")>()),
  maybeEditorService: () => ({ saveAll: m.save }),
}));
vi.mock("@/features/vcs/diffWindowSave", () => ({ saveDiffWindows: m.diff }));
vi.mock("@/features/vcs/changelists", async (load) => ({
  ...(await load<typeof import("@/features/vcs/changelists")>()),
  flushChangelists: m.flush,
}));
import { saveAll } from "@/features/vcs/ops";
beforeEach(() => {
  vi.resetAllMocks();
  m.diff.mockResolvedValue(undefined);
  m.flush.mockResolvedValue(undefined);
});
it("strict save propagates editor failure", async () => {
  m.save.mockRejectedValue(new Error("editor save failed"));
  await expect(saveAll({ strict: true })).rejects.toThrow("editor save failed");
  expect(m.flush).not.toHaveBeenCalled();
});
it("ordinary git save retains existing best-effort behavior", async () => {
  m.save.mockRejectedValue(new Error("editor save failed"));
  await expect(saveAll()).resolves.toBeUndefined();
  expect(m.flush).toHaveBeenCalledOnce();
});
