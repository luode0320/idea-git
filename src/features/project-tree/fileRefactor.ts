/**
 * Move / rename of files and folders as a refactoring (IDEA's Move / Rename on
 * files): the move itself, one step that Undo reverts.
 */
import type { FileMove, UndoOutcome, WorkspaceEdit } from "@/bindings";
import { withEditorsFollowing } from "@/editor/fileMoves";
import { call, commands, isTauri } from "@/platform/ipc";
import { tx } from "@/platform/i18n";
import { notifications } from "@/workbench/contributions";
import { projectFs } from "./fs";
import { nameOf, parentOf } from "./paths";
import { useProjectTree } from "./store";

/** What the refactoring talks to: the backend in the app, the project fs elsewhere (tests, browser). */
export interface FileRefactorBackend {
  move(moves: FileMove[], edit: WorkspaceEdit, label: string): Promise<number>;
  undo(id: number): Promise<UndoOutcome>;
}

const empty: WorkspaceEdit = { files: [] };

export const tauriRefactorBackend: FileRefactorBackend = {
  move: (moves, edit, label) => call(commands.refactorMoveFiles(moves, edit, label)),
  undo: (id) => call(commands.refactorUndoFileMove(id)),
};

/** Plain-browser / test backend: moves through the project fs. */
export function memoryRefactorBackend(): FileRefactorBackend {
  const records = new Map<number, FileMove[]>();
  let next = 0;
  const fs = () => projectFs(useProjectTree.getState().root ?? "/");
  return {
    async move(moves) {
      const done: FileMove[] = [];
      try {
        for (const m of moves) {
          // oxlint-disable-next-line no-await-in-loop -- moves apply in order; a failure rolls back only the completed ones
          await fs().rename(m.from, m.to);
          done.push(m);
        }
      } catch (e) {
        for (const m of done.reverse())
          // oxlint-disable-next-line no-await-in-loop -- rollback undoes the completed moves in reverse order
          await fs()
            .rename(m.to, m.from)
            .catch(() => {});
        throw e;
      }
      records.set(++next, moves);
      return next;
    },
    async undo(id) {
      const moves = records.get(id);
      if (!moves) throw new Error("The refactoring can no longer be undone");
      records.delete(id);
      const back = [...moves].reverse().map((m) => ({ from: m.to, to: m.from }));
      for (const m of back)
        // oxlint-disable-next-line no-await-in-loop -- undo restores the moves in reverse order
        await fs().rename(m.from, m.to);
      return { moves: back, conflicts: [] };
    },
  };
}

let backendOverride: FileRefactorBackend | null = null;
let memoryBackend: FileRefactorBackend | null = null;

export function refactorBackend(): FileRefactorBackend {
  if (backendOverride) return backendOverride;
  if (isTauri()) return tauriRefactorBackend;
  return (memoryBackend ??= memoryRefactorBackend());
}

/** Tests: replace the backend (null restores the default). */
export function setRefactorBackendForTests(b: FileRefactorBackend | null) {
  backendOverride = b;
  memoryBackend = null;
}

// ---------------------------------------------------------------------------
// Run / undo

let lastMove: { id: number; title: string; seq: number } | null = null;
let fileOperations = 0;

/** Orders file operations (move / rename, delete) for Undo, which reverts the latest. */
export const nextFileOperation = () => ++fileOperations;

/** The latest file refactoring that Undo reverts. */
export function lastFileRefactoring() {
  return lastMove;
}

export type RefactorStatus = "done" | "cancelled" | "failed";

function describeMoves(moves: readonly FileMove[], label: string): string {
  if (moves.length !== 1) return `${label} ${moves.length} items`;
  const m = moves[0]!;
  return parentOf(m.from) === parentOf(m.to)
    ? `Rename '${nameOf(m.from)}' to '${nameOf(m.to)}'`
    : `Move '${nameOf(m.from)}' to '${nameOf(parentOf(m.to))}'`;
}

/** Runs the refactoring: moves the files and offers Undo. */
export async function runFileRefactoring(moves: FileMove[], label: "Move" | "Rename"): Promise<RefactorStatus> {
  if (!moves.length) return "cancelled";
  const backend = refactorBackend();
  const title = describeMoves(moves, label);
  let id: number;
  try {
    id = await withEditorsFollowing(
      () => backend.move(moves, empty, label),
      () => moves,
    );
  } catch (e) {
    notifications().notify({
      level: "error",
      title: `${label === "Move" ? "Cannot move" : "Cannot rename"} ${moves.length === 1 ? nameOf(moves[0]!.from) : `${moves.length} items`}`,
      body: e instanceof Error ? e.message : String(e),
    });
    return "failed";
  }
  lastMove = { id, title, seq: nextFileOperation() };
  notifications().notify({
    level: "info",
    title,
    actions: [{ label: "Undo", run: () => void undoFileRefactoring(id) }],
    key: "project.refactor.done",
  });
  return "done";
}

/** Undo: moves the files back. */
export async function undoFileRefactoring(id = lastMove?.id): Promise<boolean> {
  if (id === undefined) {
    notifications().notify({ level: "info", title: "Nothing to undo", key: "project.refactor.undo" });
    return false;
  }
  const backend = refactorBackend();
  let outcome: UndoOutcome;
  try {
    outcome = await withEditorsFollowing(
      () => backend.undo(id),
      (o) => o.moves,
    );
  } catch (e) {
    notifications().notify({
      level: "error",
      title: "Cannot undo",
      body: e instanceof Error ? e.message : String(e),
      key: "project.refactor.undo",
    });
    return false;
  }
  if (lastMove?.id === id) lastMove = null;
  notifications().notify({
    level: outcome.conflicts.length ? "warning" : "info",
    title: "Refactoring undone",
    body: outcome.conflicts.length
      ? tx`Changed since the refactoring, not reverted: ${outcome.conflicts.map(nameOf).join(", ")}`
      : undefined,
    key: "project.refactor.done",
  });
  return true;
}
