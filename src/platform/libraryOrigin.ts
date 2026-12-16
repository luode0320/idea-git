/**
 * java-analyzer wrote extracted library sources and generated stubs to regular `.java`
 * files in its cache directory. Paths inside that cache still identify the library a file
 * belongs to, so tabs, External Libraries and breakpoint guards treat them as library files.
 */
import { create } from "zustand";

const JAVA_ANALYZER_CACHE_RE = /(?:^|[\\/])java-analyzer[\\/]sources[\\/](src|stubs)[\\/][0-9a-f]{16}[\\/](.+)$/i;

/** The archive entry a library file in java-analyzer's cache was extracted or generated from. */
export interface LibrarySourceOrigin {
  archive: string;
  entry: string;
  binaryArchive: string | null;
  decompiled: boolean;
}

/** Whether `path` sits inside java-analyzer's default materialized library cache. */
export function isJavaAnalyzerCachePath(path: string): boolean {
  return JAVA_ANALYZER_CACHE_RE.test(path);
}

/** Whether `path` sits inside java-analyzer's generated-stub cache folder. */
export function isJavaAnalyzerStubCachePath(path: string): boolean {
  const m = JAVA_ANALYZER_CACHE_RE.exec(path);
  return !!m && m[1]!.toLowerCase() === "stubs";
}

/** Package name guessed from a java-analyzer cache path. */
export function javaAnalyzerCacheFallbackPackage(path: string): string | null {
  const m = JAVA_ANALYZER_CACHE_RE.exec(path);
  if (!m) return null;
  const rel = m[2]!.replace(/\\/g, "/");
  const segs = rel.split("/").filter(Boolean);
  segs.pop();
  return segs.length ? segs.join(".") : null;
}

interface LibraryOriginsState {
  byPath: Record<string, LibrarySourceOrigin | null | undefined>;
  version: number;
}

export const useLibrarySourceOrigins = create<LibraryOriginsState>(() => ({ byPath: {}, version: 0 }));

/** Whether `path` is a java-analyzer decompiled stub whose lines do not align with bytecode. */
export function isDecompiledLibraryStub(path: string): boolean {
  return isJavaAnalyzerStubCachePath(path);
}

/** Package label for a materialized java-analyzer library file, or `null` for ordinary files. */
export function materializedLibraryContainer(path: string): string | null {
  return isJavaAnalyzerCachePath(path) ? javaAnalyzerCacheFallbackPackage(path) : null;
}
