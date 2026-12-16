//! Workspace edits of the MCP tools: checked against the open documents, then applied
//! through the document layer so open editors and Local History stay in step.

use super::blocking;
use crate::Host;
use ide_command::command;
use ide_core::{IdeResult, WorkspaceEdit};

/// Applies a (previewed) workspace edit, e.g. after rename confirmation.
#[command(trust = always)]
pub async fn apply_workspace_edit(host: &Host, window: &str, edit: WorkspaceEdit) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || {
        record_before_multi_file_edit(&project, &edit);
        project.documents.apply_workspace_edit(&edit)
    })
    .await
}

/// Checks a workspace edit before it is applied, filling in the versions of the documents it
/// edits.
#[command(trust = always)]
pub async fn prepare_workspace_edit(host: &Host, window: &str, mut edit: WorkspaceEdit) -> IdeResult<WorkspaceEdit> {
    let project = host.project(window)?;
    blocking(move || {
        project.documents.prepare_workspace_edit(&mut edit)?;
        Ok(edit)
    })
    .await
}

#[command(trust = always)]
pub async fn undo_workspace_edit(host: &Host, window: &str, id: u32) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || project.documents.undo_workspace_edit(id)).await
}

#[command(trust = always)]
pub async fn redo_workspace_edit(host: &Host, window: &str, id: u32) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || project.documents.redo_workspace_edit(id)).await
}

/// Applies a workspace edit of the MCP tools: undoable the same way, but the UI does not
/// announce it as a refactoring.
pub async fn apply_agent_workspace_edit(host: &Host, window: &str, edit: WorkspaceEdit) -> IdeResult<()> {
    let project = host.project(window)?;
    blocking(move || {
        record_before_multi_file_edit(&project, &edit);
        project.documents.apply_agent_workspace_edit(&edit)
    })
    .await
}

/// Multi-file edits leave a Local History point to go back to.
fn record_before_multi_file_edit(project: &crate::Project, edit: &WorkspaceEdit) {
    let paths: Vec<&std::path::Path> = edit
        .files
        .iter()
        .filter_map(|f| match f {
            ide_core::FileEdit::Edit { path, .. } => Some(&**path),
            _ => None,
        })
        .collect();
    if edit.files.len() > 1 {
        project.record_before_refactoring(&paths, "Apply changes");
    }
}

ide_command::domain!(
    workspace_edits: apply_workspace_edit, prepare_workspace_edit, undo_workspace_edit, redo_workspace_edit
);
