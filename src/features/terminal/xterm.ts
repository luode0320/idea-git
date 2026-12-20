import { Unicode11Addon } from "@xterm/addon-unicode11";
import { Terminal, type ITerminalInitOnlyOptions, type ITerminalOptions } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";

/** Creates the xterm instance used by every terminal session (Unicode 11 widths). */
export function createXterm(options: ITerminalOptions & ITerminalInitOnlyOptions): Terminal {
  const term = new Terminal({ ...options, allowProposedApi: true });
  term.loadAddon(new Unicode11Addon());
  term.unicode.activeVersion = "11";
  return term;
}
