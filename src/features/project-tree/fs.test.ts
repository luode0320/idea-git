import { afterEach, describe, expect, it, vi } from "vitest";
import { commands } from "@/platform/ipc";
import { tauriFs } from "./fs";

afterEach(() => vi.restoreAllMocks());

describe("client file routing", () => {
  it("uses project copy for a local destination", async () => {
    const copy = vi.spyOn(commands, "fsCopy").mockResolvedValue({ status: "ok", data: null });
    await tauriFs.importLocal("/client/a", "/project/a");
    expect(copy).toHaveBeenCalledWith("/client/a", "/project/a");
  });
});
