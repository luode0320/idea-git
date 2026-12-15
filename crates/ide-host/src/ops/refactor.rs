//! File move / rename: the VCS index bookkeeping that travels with it, the move
//! itself (one undoable step) and its undo.
use crate::Host;
use ide_command::command;

use ide_core::{IdeResult, WorkspaceEdit};
use ide_workspace::FileMove;
use ide_workspace::UndoOutcome;
use std::path::PathBuf;

use super::blocking;

fn pairs(moves: &[FileMove]) -> Vec<(PathBuf, PathBuf)> {
    moves.iter().map(|m| (m.from.to_path_buf(), m.to.to_path_buf())).collect()
}

/// Applies `edit` (from [`refactor_file_move_edits`], possibly empty), moves the
/// files and records each destination's VCS index entries. Returns the id for
/// [`refactor_undo_file_move`].
#[command(trust = always)]
pub async fn refactor_move_files(
    host: &Host,
    window: &str,
    moves: Vec<FileMove>,
    edit: WorkspaceEdit,
    label: String,
) -> IdeResult<u32> {
    let project = host.project(window)?;
    let p = project.clone();
    let moved = moves.clone();
    let primary = pairs(&moves);
    let companions = super::moves::companions(&moves);
    let id = blocking(move || {
        let apply = |e: &WorkspaceEdit| p.documents.apply_file_move_edits(e);
        p.moves.perform(&p.documents, Some(&p.history), &moved, &edit, &label, &apply)
    })
    .await?;
    let p = project.clone();
    blocking(move || {
        let moved = super::moves::record_moves(&p, &primary, &companions, None);
        let mut index_moves = p.index_moves.lock();
        index_moves.insert(id, moved);
        index_moves.retain(|id, _| p.moves.can_undo(*id));
        Ok(())
    })
    .await?;
    Ok(id)
}

/// Undoes a file move: moves back and reverts the reference updates.
#[command(trust = always)]
pub async fn refactor_undo_file_move(host: &Host, window: &str, id: u32) -> IdeResult<UndoOutcome> {
    let project = host.project(window)?;
    let p = project.clone();
    let outcome = blocking(move || {
        let outcome = p.moves.undo(&p.documents, id)?;
        // The moves made to take them back (`from` is where the refactoring put the file). Only
        // the index entries the refactoring carried go back: one already at `from` stays.
        let carried = p.index_moves.lock().remove(&id).unwrap_or_default();
        super::moves::record_moves(&p, &pairs(&outcome.moves), &[], Some(&carried));
        Ok(outcome)
    })
    .await?;
    Ok(outcome)
}

ide_command::domain!(
    refactor:
    refactor_move_files,
    refactor_undo_file_move,
);
