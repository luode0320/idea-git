// exemption: 单文件超过 200 行；信任对话框、受限横幅、信任流程与动作注册共用同一份 usePrompt 状态，拆分会跨文件共享模块级状态并复制同一套提示逻辑。
import { useEffect, useState } from "react";
import { create } from "zustand";
import { executeAction, registerActions } from "@/platform/actions";
import { call, callDesktop, commands, onIdeEvent, type TrustStatus } from "@/platform/ipc";
import { dirname, useProject } from "@/platform/project";
import { isRemoteRoot } from "@/platform/remote";
import { provideProjectTrustPrompt, type ProjectTrustScope } from "@/platform/projectTrust";
import { askOverSplash } from "@/platform/splash";
import { registerOverlay, registerWorkbenchBanner } from "@/workbench/contributions";
import { Button, Checkbox, Dialog, T } from "@/ui";
import styles from "./trust.module.css";

const usePrompt = create<{
  path: string | null;
  scope: ProjectTrustScope;
  requireTrust: boolean;
  folder: boolean;
  isCurrent?: () => boolean;
  finish: ((open: boolean) => void) | null;
}>(() => ({
  path: null,
  scope: "current",
  requireTrust: false,
  folder: false,
  finish: null,
}));

/** 弹出信任询问所需的选项。 */
interface TrustPromptOptions {
  scope: ProjectTrustScope;
  requireTrust?: boolean;
  isCurrent?: () => boolean;
}

/**
 * 单行展示路径，过长时省略中间部分，保留末尾文件夹名可见。
 *
 * [参数] path：待展示的完整路径。
 * [返回] JSX.Element：带完整路径 title 的单行路径片段。
 * 最近修改时间：2026-12-19 19:44:16 恢复信任入口并统一中文注释与函数头。
 */
function PathLine({ path }: { path: string }) {
  const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return (
    <span className={styles.pathLine} title={path}>
      <span className={styles.pathHead}>{path.slice(0, Math.max(cut, 0))}</span>
      <span className={styles.pathTail}>{path.slice(Math.max(cut, 0))}</span>
    </span>
  );
}

/**
 * 信任询问对话框：展示待信任项目路径，提供受限模式预览、不打开与信任三个选择。
 *
 * [参数] 无。
 * [返回] JSX.Element：信任询问对话框。
 * 最近修改时间：2026-12-19 19:44:16 恢复信任入口并裁剪为本地信任流程。
 */
function TrustDialog() {
  const { path, folder, requireTrust } = usePrompt();
  return (
    <Dialog
      open={!!path}
      icon="warning"
      width={600}
      className={styles.trustDialog}
      blockWorkbenchShortcuts
      title="Trust and Open Project?"
      onClose={() => void executeAction("project.dontOpen")}
      buttons={[
        ...(requireTrust
          ? []
          : [
              {
                label: "Preview in Restricted Mode",
                autoFocus: true,
                onClick: () => void executeAction("project.previewRestricted"),
              },
            ]),
        { label: "Don't Open", role: "cancel", autoFocus: requireTrust },
        {
          label: folder ? "Trust Folder" : "Trust Project",
          role: "default",
          onClick: () => void executeAction("project.trust"),
        },
      ]}
      footerStart={
        <Checkbox
          checked={folder}
          onChange={(folder) => usePrompt.setState({ folder })}
          className={styles.folderOption}
          label={
            <span className={styles.folderLabel}>
              <span className={styles.folderPrefix}>
                <T>Trust projects in</T>
              </span>{" "}
              <PathLine path={path ? dirname(path) : ""} />
            </span>
          }
        />
      }
    >
      <div className={styles.promptContent}>
        <PathLine path={path ?? ""} />
        <p>
          <T>Loading, running or building a project may execute potentially malicious code from its build scripts.</T>
        </p>
        {!requireTrust && (
          <p className={styles.restrictedPreview}>
            <T>
              If you don't trust the source, preview the project in Restricted Mode, where project commands and tools
              can't run.
            </T>
          </p>
        )}
      </div>
    </Dialog>
  );
}

/**
 * 找出工作区中第一个未信任的项目，用于受限横幅提示与补充信任。
 *
 * [参数] 无。
 * [返回] Promise<TrustStatus | null>：首个未信任项目的状态；当前项目不是工作区首项或没有未信任项时为 null。
 * 最近修改时间：2026-12-19 19:44:16 恢复信任入口并统一中文注释与函数头。
 */
async function untrustedAttachment() {
  const project = useProject.getState().project;
  if (!project?.workspace || project.workspace.projects[0] !== project.root) return null;
  for (const path of project.workspace.projects) {
    // oxlint-disable-next-line no-await-in-loop -- 按工作区顺序返回第一个未信任项目，命中后不再查询后续路径。
    const status = await call(commands.projectTrustStatus(path)).catch(() => null);
    if (status && !status.trusted) return status;
  }
  return null;
}

/**
 * 受限模式横幅：项目未信任时提示受限状态，并提供「信任项目」按钮。
 *
 * [参数] 无。
 * [返回] JSX.Element | null：项目受限时渲染横幅，否则不渲染。
 * 最近修改时间：2026-12-19 19:44:16 恢复信任入口并统一中文注释与函数头。
 */
function RestrictedBanner() {
  const project = useProject((s) => s.project);
  const restricted = project?.trusted === false;
  const [blocker, setBlocker] = useState<{
    project: typeof project;
    path: string | null;
  } | null>(null);
  const path = blocker?.project === project ? blocker.path : null;
  useEffect(() => {
    let active = true;
    if (restricted)
      void untrustedAttachment().then((status) => {
        if (active) setBlocker({ project, path: status?.root ?? null });
      });
    return () => {
      active = false;
    };
  }, [project, restricted]);
  return restricted ? (
    <div className={styles.banner} role="status">
      <span>
        <T>Restricted Mode: project commands and tools are disabled.</T>
      </span>
      {path && <PathLine path={path} />}
      <Button onClick={() => void executeAction("project.trust")}>
        <T>Trust Project</T>
      </Button>
    </div>
  ) : null;
}

/**
 * 提交当前信任询问的结果：本地项目写入桌面进程，当前项目写入宿主并刷新项目状态。
 *
 * [参数] trusted：true 为信任并打开，false 为以受限模式预览。
 * [返回] Promise<void>：决定写入并结束当前询问后完成。
 * 最近修改时间：2026-12-19 19:44:16 裁剪远程信任分支并统一中文注释。
 */
async function decide(trusted: boolean) {
  const pending = usePrompt.getState();
  const path = pending.path ?? useProject.getState().project?.root;
  if (!path || (pending.requireTrust && !trusted)) return;
  const stillPending = () => usePrompt.getState().finish === pending.finish;
  const cancelIfStale = () => {
    if (pending.isCurrent?.() !== false) return false;
    if (stillPending()) pending.finish?.(false);
    return true;
  };
  if (cancelIfStale()) return;
  const folder = trusted && pending.folder;
  if (pending.scope === "local") {
    await callDesktop("project_trust_set", { path, trusted, folder });
  } else {
    await call(commands.projectTrustSet(path, trusted, folder));
    if (cancelIfStale()) return;
    if (isRemoteRoot(path)) await call(commands.remoteTrustSet(trusted, folder));
    const project = await commands.projectCurrent();
    if (cancelIfStale()) return;
    if (project) useProject.setState({ project, settings: project.settings });
  }
  if (stillPending()) pending.finish?.(true);
}

/**
 * 弹出信任询问并等待用户选择；新询问会先结束上一个未完成的询问。
 *
 * [参数] status：后端返回的信任状态；options：询问作用域、是否必须信任与项目是否仍有效的判断。
 * [返回] Promise<boolean>：用户选择继续打开（信任或受限预览）时为 true，取消时为 false。
 * 最近修改时间：2026-12-19 19:44:16 改用选项对象并统一中文函数头。
 */
function promptForTrust(status: TrustStatus, options: TrustPromptOptions): Promise<boolean> {
  const { scope, requireTrust = false, isCurrent } = options;
  usePrompt.getState().finish?.(false);
  const answer = new Promise<boolean>((resolve) =>
    usePrompt.setState({
      path: status.root,
      scope,
      requireTrust,
      folder: false,
      isCurrent,
      finish: (open) => {
        usePrompt.setState({
          path: null,
          scope: "current",
          requireTrust: false,
          finish: null,
          folder: false,
          isCurrent: undefined,
        });
        resolve(open);
      },
    }),
  );
  askOverSplash(answer);
  return answer;
}

/**
 * 响应「信任项目」动作：没有待处理询问时，先找出工作区里第一个未信任的项目并弹出询问。
 *
 * [参数] 无。
 * [返回] Promise<void>：信任流程结束后完成。
 * 最近修改时间：2026-12-19 19:44:16 改用选项对象并统一中文函数头。
 */
async function trustProject() {
  if (!usePrompt.getState().path) {
    const status = await untrustedAttachment();
    if (status) {
      await promptForTrust(status, { scope: "current" });
      return;
    }
  }
  await decide(true);
}

/**
 * 激活项目信任功能：注册信任询问回调、对话框浮层、受限横幅与项目动作。
 *
 * [参数] 无。
 * [返回] () => void：注销全部注册并结束未完成的询问。
 * 最近修改时间：2026-12-19 19:44:16 裁剪远程信任与设置页并统一中文注释。
 */
export function activate(): () => void {
  const disposers = [
    // exemption: 回调签名由 provideProjectTrustPrompt 的框架契约固定为 (path, scope, requireTrust, isCurrent)。
    provideProjectTrustPrompt(async (path, scope, requireTrust, isCurrent) => {
      const status = await (scope === "local"
        ? callDesktop<TrustStatus>("project_trust_status", { path })
        : call(commands.projectTrustStatus(path)));
      if (isCurrent?.() === false) return false;
      if (requireTrust) return status.trusted || promptForTrust(status, { scope, requireTrust: true, isCurrent });
      if (scope === "current" && isRemoteRoot(path)) {
        // 服务端回答远程机器上的信任；本机运行的命令需要本机自己的决定。
        const desktop = await call(commands.remoteTrustStatus());
        if (status.decided && desktop.decided && status.trusted === desktop.trusted) return true;
        return promptForTrust(status, { scope, isCurrent });
      }
      if (status.decided) return true;
      return promptForTrust(status, { scope, isCurrent });
    }),
    registerOverlay({ id: "project.trustDialog", component: TrustDialog }),
    registerWorkbenchBanner({
      id: "project.restrictedMode",
      component: RestrictedBanner,
    }),
    registerActions([
      {
        id: "project.trust",
        title: "Trust Project",
        category: "Project",
        // 项目打开期间也可能弹出信任询问，需要此时仍可执行。
        whileProjectOpens: true,
        run: trustProject,
      },
      {
        id: "project.previewRestricted",
        title: "Preview in Restricted Mode",
        category: "Project",
        whileProjectOpens: true,
        hidden: true,
        run: () => decide(false),
      },
      {
        id: "project.dontOpen",
        title: "Don't Open",
        category: "Project",
        whileProjectOpens: true,
        hidden: true,
        run: () => usePrompt.getState().finish?.(false),
      },
      {
        id: "project.revokeTrust",
        title: "Revoke Trust",
        category: "Project",
        run: async ({ arg }) => {
          const path = typeof arg === "string" ? arg : useProject.getState().project?.root;
          if (!path) return;
          await call(commands.projectTrustSet(path, false, false));
        },
      },
    ]),
    onIdeEvent("projectTrustChanged", (e) => {
      const project = useProject.getState().project;
      if (project?.root === e.root) useProject.setState({ project: { ...project, trusted: e.trusted } });
    }),
  ];
  return () => {
    usePrompt.getState().finish?.(false);
    disposers.reverse().forEach((dispose) => dispose());
  };
}
