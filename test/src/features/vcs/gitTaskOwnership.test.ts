import { expect, it, vi } from "vitest";

const m = vi.hoisted(() => ({ incoming: vi.fn<() => Promise<void> | undefined>() }));
vi.mock("@/features/vcs/incomingRequest", () => ({ cancelIncomingCheck: m.incoming }));
import { provideNotificationService } from "@/workbench/contributions";
import { runGitOperationWith } from "@/features/vcs/ops";
import { useVcs } from "@/features/vcs/store";
import { useProject } from "@/platform/project";

it("uses the supplied identity while waiting for an incoming task", async () => {
  provideNotificationService({ notify: () => {}, expire: () => {} });
  const original = useProject.getState().project;
  const project = { root: "/p", isGit: true } as NonNullable<typeof original>;
  useProject.setState({ project });
  useVcs.setState({ remoteBusy: null });
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  m.incoming.mockReturnValueOnce(gate);
  const invoked = vi.fn(async () => null);
  try {
    const running = runGitOperationWith(
      null,
      { progress: "Starting pull replay", success: null, failure: "failed" },
      invoked,
      true,
      () => useProject.getState().project?.root === project.root,
    );
    useProject.setState({ project: { ...project } });
    release();
    expect(await running).toBe(true);
    expect(invoked).toHaveBeenCalledOnce();
  } finally {
    useVcs.setState({ remoteBusy: null });
    useProject.setState({ project: original });
  }
});

it("does not report user cancellation when the project changes while waiting", async () => {
  provideNotificationService({ notify: () => {}, expire: () => {} });
  const original = useProject.getState().project;
  const project = { root: "/p", isGit: true } as NonNullable<typeof original>;
  useProject.setState({ project });
  useVcs.setState({ remoteBusy: null });
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  m.incoming.mockReturnValueOnce(gate);
  const invoked = vi.fn(async () => null);
  const reportPause = vi.fn(() => false);
  try {
    const running = runGitOperationWith(
      null,
      { progress: "Starting pull replay", success: null, failure: "failed", reportPause },
      invoked,
      true,
      () => useProject.getState().project?.root === project.root,
    );
    useProject.setState({ project: { ...project, root: "/other" } });
    release();
    expect(await running).toBe(false);
    expect(invoked).not.toHaveBeenCalled();
    expect(reportPause).not.toHaveBeenCalled();
  } finally {
    useVcs.setState({ remoteBusy: null });
    useProject.setState({ project: original });
  }
});

it("releases its lock after the same project object is updated", async () => {
  provideNotificationService({ notify: () => {}, expire: () => {} });
  const original = useProject.getState().project;
  const project = { root: "/p", isGit: true } as NonNullable<typeof original>;
  useProject.setState({ project });
  useVcs.setState({ remoteBusy: null });
  let release!: () => void;
  let entered!: () => void;
  const waiting = new Promise<void>((resolve) => {
    entered = resolve;
  });
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  try {
    const running = runGitOperationWith(
      null,
      { progress: "Starting pull replay", success: null, failure: "failed" },
      async () => {
        entered();
        await gate;
        return null;
      },
      true,
    );
    await waiting;
    useProject.setState({ project: { ...project } });
    release();
    await running;
    expect(useVcs.getState().remoteBusy).toBeNull();
  } finally {
    useVcs.setState({ remoteBusy: null });
    useProject.setState({ project: original });
  }
});

it("does not release a replacement task lock after the original lock was reset", async () => {
  provideNotificationService({ notify: () => {}, expire: () => {} });
  useVcs.setState({ remoteBusy: null });
  const original = useProject.getState().project;
  useProject.setState({ project: { root: "/old", isGit: true } as NonNullable<typeof original> });
  let release!: () => void;
  let entered!: () => void;
  const waiting = new Promise<void>((resolve) => {
    entered = resolve;
  });
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const running = runGitOperationWith(
    null,
    { progress: "Starting pull replay", success: null, failure: "failed" },
    async () => {
      entered();
      await gate;
      return null;
    },
    true,
  );
  await waiting;
  const title = useVcs.getState().remoteBusy;
  expect(title).toBeTruthy();
  useProject.setState({ project: { root: "/new", isGit: true } as NonNullable<typeof original> });
  useVcs.setState({ remoteBusy: null });
  useVcs.setState({ remoteBusy: title });
  release();
  await running;
  expect(useVcs.getState().remoteBusy).toBe(title);
  useVcs.setState({ remoteBusy: null });
  useProject.setState({ project: original });
});
