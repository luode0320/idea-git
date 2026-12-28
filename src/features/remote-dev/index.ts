/**
 * Remote development: opens a project on an SSH host. The backend
 * (`gitidea-server`) runs there and this window routes its commands to it
 * (platform/remote.ts).
 */
import { registerActions } from "@/platform/actions";
import { disconnectRemote } from "@/platform/remote";
import { registerOverlay } from "@/workbench/contributions";
import { closeConnectDialog, ConnectHost, showConnect } from "./ConnectDialog";

export function activate(): () => void {
  const disposers = [
    registerOverlay({ id: "remote.connect", component: ConnectHost }),
    registerActions([
      {
        id: "remote.connect",
        title: "Remote Development…",
        description: "Opens a project on an SSH host.",
        category: "File",
        icon: "remote",
        keywords: ["ssh", "remote", "server", "gateway", "connect", "host"],
        run: () => showConnect(),
      },
      {
        id: "remote.disconnect",
        title: "Disconnect from Remote Host",
        category: "File",
        keywords: ["ssh", "remote", "close"],
        when: "projectRemote",
        run: () => disconnectRemote(),
      },
    ]),
  ];
  return () => {
    disposers.reverse().forEach((d) => d());
    closeConnectDialog();
  };
}
