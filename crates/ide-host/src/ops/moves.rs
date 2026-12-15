//! 文件移动/重命名后的版本控制记账。
//! 语言服务驱动的重命名编辑已随语言智能面裁剪，这里保留 Git 索引条目移动与其他后端的移动记录。
use crate::Project;
use ide_workspace::FileMove;
use std::collections::HashSet;
use std::path::PathBuf;

fn pairs(moves: &[FileMove]) -> Vec<(PathBuf, PathBuf)> {
    moves.iter().map(|m| (m.from.to_path_buf(), m.to.to_path_buf())).collect()
}

/// 告知每个目标路径所属的版本控制后端这些移动：Git 在同一仓库内两端时移动索引条目
/// （嵌套仓库拥有自己的文件，而非外层仓库）。伴随文件（Unity 资源的 `.meta`）只交给 Git。
/// `only` 给出时 Git 只移动这些路径的条目。返回 Git 条目移到的位置。
pub(crate) fn record_moves(
    project: &Project,
    moves: &[(PathBuf, PathBuf)],
    companions: &[(PathBuf, PathBuf)],
    only: Option<&HashSet<PathBuf>>,
) -> HashSet<PathBuf> {
    let mut moved = HashSet::new();
    let all = moves.iter().map(|m| (m, false)).chain(companions.iter().map(|m| (m, true)));
    for ((from, to), companion) in all {
        let source = project.with_backend_of(from, |r| Ok(r.root().to_path_buf())).ok();
        let Ok(recorded) = project.with_backend_of(to, |r| {
            Ok(match r.as_git() {
                Some(git) if project.is_trusted() && source.as_deref() == Some(r.root()) => {
                    git.move_index_entries(from, to, only)
                }
                Some(_) => Ok(Vec::new()),
                None if companion => Ok(Vec::new()),
                None => r.file_moved(from, to).map(|()| Vec::new()),
            })
        }) else {
            continue;
        };
        match recorded {
            Ok(paths) => moved.extend(paths),
            Err(e) => {
                tracing::warn!("vcs file_moved {} → {}: {e}", from.display(), to.display());
                project.sink.emit(ide_core::IdeEvent::Notify {
                    level: ide_core::event::NotifyLevel::Error,
                    title: "Could not update version control for the moved files".into(),
                    body: Some(e.message),
                });
            }
        }
    }
    moved
}

/// 随 `moves` 一起移动的文件（Unity 资源的 `.meta`），在移动前读取。
pub(crate) fn companions(moves: &[FileMove]) -> Vec<(PathBuf, PathBuf)> {
    let expanded = ide_workspace::file_ops::expand_moves(moves).unwrap_or_default();
    let primary = pairs(moves);
    pairs(&expanded).into_iter().filter(|m| !primary.iter().any(|o| o.0 == m.0)).collect()
}
