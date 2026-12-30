import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

async function freshCommitStore() {
  vi.resetModules();
  return (await import("../commitStore")).useCommit.getState();
}

describe("Commit tool window grouping defaults", () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => localStorage.clear());

  it("groups changes by directory by default, as IntelliJ's changes tree does", async () => {
    expect((await freshCommitStore()).groupByDir).toBe(true);
  });

  it("groups changes by staging state by default", async () => {
    expect((await freshCommitStore()).groupByStaging).toBe(true);
  });

  it("keeps a Staging State choice the user already stored", async () => {
    localStorage.setItem("gitidea.vcs.groupByStaging", "false");
    expect((await freshCommitStore()).groupByStaging).toBe(false);
    localStorage.setItem("gitidea.vcs.groupByStaging", "true");
    expect((await freshCommitStore()).groupByStaging).toBe(true);
  });

  it("keeps a Directory choice the user already stored", async () => {
    localStorage.setItem("gitidea.vcs.groupByDir", "false");
    expect((await freshCommitStore()).groupByDir).toBe(false);
    localStorage.setItem("gitidea.vcs.groupByDir", "true");
    expect((await freshCommitStore()).groupByDir).toBe(true);
  });
});
