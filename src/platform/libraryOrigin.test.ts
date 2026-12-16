import { describe, expect, it } from "vitest";
import { classFileBreakpointReason } from "./classFiles";
import {
  isDecompiledLibraryStub,
  isJavaAnalyzerCachePath,
  isJavaAnalyzerStubCachePath,
  javaAnalyzerCacheFallbackPackage,
  materializedLibraryContainer,
} from "./libraryOrigin";

describe("java-analyzer cache paths and stub breakpoint guard", () => {
  const srcPath = "/Users/u/Library/Caches/java-analyzer/sources/src/0123456789abcdef/java/util/ArrayList.java";
  const stubPath = "/Users/u/Library/Caches/java-analyzer/sources/stubs/fedcba9876543210/org/demo/Bar.java";

  it("detects default cache paths and extracts fallback package names", () => {
    expect(isJavaAnalyzerCachePath(srcPath)).toBe(true);
    expect(isJavaAnalyzerStubCachePath(srcPath)).toBe(false);
    expect(isJavaAnalyzerStubCachePath(stubPath)).toBe(true);
    expect(javaAnalyzerCacheFallbackPackage(srcPath)).toBe("java.util");
    expect(javaAnalyzerCacheFallbackPackage(stubPath)).toBe("org.demo");
    expect(isJavaAnalyzerCachePath("/workspace/src/Main.java")).toBe(false);
    expect(materializedLibraryContainer(stubPath)).toBe("org.demo");
    expect(materializedLibraryContainer("/workspace/src/Main.java")).toBeNull();
  });

  it("guards breakpoints on decompiled stubs", () => {
    expect(isDecompiledLibraryStub(stubPath)).toBe(true);
    expect(classFileBreakpointReason(stubPath)).toContain("decompiled stubs");
    expect(isDecompiledLibraryStub(srcPath)).toBe(false);
  });
});
