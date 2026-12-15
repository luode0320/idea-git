//! 容器运行目标的最小辅助：Docker 端点解析、本机校验与容器内项目根目录。
//! 完整容器执行面已随裁剪移除（ops::run 已删除），这里只保留 SDK 等保留模块仍需要的查询函数。
use ide_core::remote_settings::{RunTarget, RunTargetKind};
use ide_core::{IdeError, IdeResult};
use ide_docker::DockerEndpoint;
use ide_remote::docker::{compose_container_root, default_container_root};
use std::path::Path;

/// 项目只能从本机的 Docker 守护进程绑定挂载。
pub(crate) fn require_local(endpoint: &DockerEndpoint, target: &RunTarget) -> IdeResult<()> {
    if !ide_docker::endpoint_is_local(endpoint)? {
        return Err(IdeError::invalid(format!(
            "Run target '{}' uses a Docker daemon on another machine: the project can only be mounted from a local one",
            target.name
        )));
    }
    Ok(())
}

/// 项目在目标容器里的位置。
pub(crate) fn container_root(endpoint: &DockerEndpoint, root: &Path, target: &RunTarget) -> IdeResult<String> {
    Ok(match target.container_root.trim() {
        "" if target.kind == RunTargetKind::Compose => {
            let json = ide_docker::compose_config(endpoint, root, &target.compose_files)?;
            compose_container_root(&json, target.service.trim(), root)?
        }
        "" => default_container_root(root),
        folder => folder.to_owned(),
    })
}

/// 目标的 Docker 连接（Services 工具窗口），按 id 查找；空 = CLI 默认守护进程。
pub(crate) fn endpoint(data_dir: &Path, target: &RunTarget) -> IdeResult<DockerEndpoint> {
    let id = target.docker_connection.trim();
    if id.is_empty() {
        return Ok(DockerEndpoint::Default);
    }
    ide_docker::load_settings(data_dir).connections.into_iter().find(|c| c.id == id).map(|c| c.endpoint).ok_or_else(
        || {
            IdeError::not_found(format!(
                "Run target '{}' uses a Docker connection that no longer exists; choose one in Settings › Run Targets",
                target.name
            ))
        },
    )
}
