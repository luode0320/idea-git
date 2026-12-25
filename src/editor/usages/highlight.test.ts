import { describe, expect, it } from "vitest";
import { usagesStatusText } from "./highlight";

describe("highlight usage status text", () => {
  it("names the symbol, count and how to remove the highlighting", () => {
    expect(usagesStatusText(1, "'x'", "Ctrl+Shift+F7")).toBe(
      "1 usage of 'x' found (press Ctrl+Shift+F7 again to remove the highlighting, Escape to remove all highlighting)",
    );
    expect(usagesStatusText(3, "'foo'", null)).toBe("3 usages of 'foo' found (Escape to remove all highlighting)");
  });
});
