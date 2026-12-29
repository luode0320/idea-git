import { afterEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { RemoteEntry } from "@/platform/ipc";

const mocks = vi.hoisted(() => ({
  remoteBootstrapList: vi.fn(),
}));

vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...real,
    commands: { ...real.commands, remoteBootstrapList: mocks.remoteBootstrapList },
  };
});

vi.mock("@/platform/remote", () => ({
  localGlobalSettings: async () => ({
    ssh: { configs: [{ id: "dev", name: "local", host: "dev.example.com" }] },
  }),
}));

vi.mock("@/workbench/projectWindow", () => ({ openRemoteProject: vi.fn() }));

import { _resetI18nForTests, setLocale } from "@/platform/i18n";
import { closeConnectDialog, ConnectHost, showConnect } from "../ConnectDialog";

const entry = (name: string, isDir = true): RemoteEntry => ({
  name,
  path: `/usr/${name}`,
  isDir,
  isSymlink: false,
  size: 0,
  mtime: null,
  permissions: "rwxr-xr-x",
});

afterEach(() => {
  closeConnectDialog();
  _resetI18nForTests();
  mocks.remoteBootstrapList.mockReset();
});

describe("ConnectDialog", () => {
  it("shows SSH configuration and remote folder names as written in Chinese", async () => {
    await act(() => setLocale("zh"));
    mocks.remoteBootstrapList.mockResolvedValueOnce({
      status: "ok",
      data: [entry("local"), entry("bin"), entry("README.md", false)],
    });
    render(<ConnectHost />);
    act(showConnect);

    // 界面文案照常翻译，而用户填写的配置名 local 保持原文。
    expect(await screen.findByRole("dialog", { name: "远程开发" })).toBeInTheDocument();
    expect(screen.getByText("SSH 配置")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "SSH 配置" })).toHaveTextContent("local");

    await userEvent.click(screen.getByRole("button", { name: "浏览…" }));
    // 远端目录 local 不随文案目录译成「本地」，路径文字与 title 都保持原文。
    const folder = await screen.findByTitle("local");
    expect(folder).toHaveTextContent("local");
    expect(screen.queryByText("本地")).toBeNull();
    expect(screen.getByTitle("README.md")).toHaveTextContent("README.md");
    // 对话框自身的按钮仍按界面语言翻译。
    expect(screen.getByRole("button", { name: "上级文件夹" })).toBeInTheDocument();
  });
});
