import { lazyPage } from "./lazyPage";
import type { PageSpec } from "./spec";

/** Tools 分组的标题与分组名：SSH 配置页与其它 Tools 页共享。 */
export const TOOLS_GROUP = "Tools";

const SshConfigsEditor = lazyPage("tools.sshConfigurations", () => import("./SshBody").then((m) => m.SshConfigsEditor));

export const SSH_PAGES: PageSpec[] = [
  {
    id: "tools.sshConfigurations",
    title: "SSH Configurations",
    group: TOOLS_GROUP,
    order: 603,
    keywords: ["ssh", "remote", "host", "server", "key pair", "private key", "password", "known_hosts", "agent"],
    sections: [
      {
        options: [
          {
            kind: "custom",
            label: "SSH Configurations",
            keywords: [
              "Host",
              "Port",
              "User name",
              "Authentication type",
              "Private key file",
              "Password",
              "Passphrase",
              "Save password",
              "Save passphrase",
              "Test Connection",
              "OpenSSH config and authentication agent",
            ],
            component: SshConfigsEditor,
          },
        ],
      },
    ],
  },
];
