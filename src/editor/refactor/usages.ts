/**
 * File usages and Find Usages notices for the project view. Usage search runs
 * through language servers, which are not part of this build; the entry points
 * stay so callers get an honest "unsupported" answer and never delete a file
 * based on a missing search.
 */
import type { Range } from "@/bindings";
import { openCodeLocation } from "@/editor/api";
import { openPopup } from "@/editor/lsp/popupStore";
import { tx } from "@/platform/i18n";
import { basename } from "@/platform/project";
import { notifications } from "@/workbench/contributions";

export { askUsagesDetected, usagesMessage } from "./SafeDeleteUsages";

/** A usage of a symbol: the file and range it was found at. */
export type Location = { path: string; range: Range };

export type FileUsages =
  | { status: "ok"; usages: Location[] }
  /** Usage search can't tell (no language server in this build). */
  | { status: "unsupported"; reason: string };

/** References to the files' symbols from other files (no language server: unsupported). */
export async function fileUsages(_paths: readonly string[], signal?: AbortSignal): Promise<FileUsages> {
  if (signal?.aborted) throw new Error("Cancelled");
  return { status: "unsupported", reason: "Usage search is not available in this build" };
}

/** Opens the usages of `symbol` as a list popup; each row opens its location. */
export function viewUsages(symbol: string, usages: readonly Location[]) {
  openPopup({
    kind: "list",
    anchor: "center",
    title: tx`Usages of '${symbol}' (${usages.length})`,
    items: usages.map((u, i) => ({
      id: `${u.path}:${u.range.start.line}:${u.range.start.col}:${i}`,
      label: basename(u.path),
      detail: `${u.range.start.line + 1}:${u.range.start.col + 1}`,
      location: { path: u.path, line: u.range.start.line },
      run: () => openCodeLocation(u.path, { line: u.range.start.line, col: u.range.start.col }),
    })),
  });
}

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * Find Usages on a file, from the project view: the usages list, or a notice
 * when there are none or no usage search is available.
 */
export async function showFileUsages(path: string): Promise<void> {
  const name = basename(path);
  let result;
  try {
    result = await fileUsages([path]);
  } catch (e) {
    notifications().notify({ level: "error", title: `Cannot find usages of '${name}'`, body: errorText(e) });
    return;
  }
  if (result.status !== "ok")
    notifications().notify({
      level: "info",
      title: `Cannot find usages of '${name}'`,
      body: result.reason,
      group: "search",
    });
  else if (!result.usages.length)
    notifications().notify({ level: "info", title: `No usages of '${name}' found`, group: "search" });
  else viewUsages(name, result.usages);
}
