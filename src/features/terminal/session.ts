/**
 * 一个终端会话：绑定到后端 PTY 的 xterm.js 实例。
 * xterm 挂在一个脱离 React 的宿主元素上（由会话自己持有），
 * 因此工具窗口隐藏或面板重新挂载时会话仍然存活。
 *
 * 这是裁剪前 session.ts 的最小重建版本：只保留内置终端面板需要的
 * spawn / attach / 写入 / 尺寸变化 / 退出 / 销毁。
 */
import type { IDisposable, Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { Channel } from "@tauri-apps/api/core";
import { writeClipboardText } from "@/platform/clipboard";
import { callDesktop, commands, isTauri, type TerminalId, type TerminalInfo } from "@/platform/ipc";
import { tx } from "@/platform/i18n";
import { notifications, registerFontZoomSurface } from "@/workbench/contributions";
import { workflowSettings } from "@/platform/workflowSettings";
import { usePlatform } from "@/platform/platformInfo";
import { useProject } from "@/platform/project";
import { readTerminalTheme, terminalFont, remeasureWhenFontsLoad, type EditorFont } from "./theme";
import { createXterm } from "./xterm";

export type SessionStatus = "idle" | "starting" | "running" | "exited" | "error";

/** 会话对外暴露的不可变快照（React 用）。 */
export interface SessionSnapshot {
  status: SessionStatus;
  exitCode: number | null;
  /** 后端 PTY id（存活或待接入时存在）。 */
  terminalId?: TerminalId | null;
  /** 后端回报的 shell 名（zsh / powershell）。 */
  title: string;
  /** 程序通过 OSC 0/2 设置的窗口标题。 */
  appTitle: string | null;
  /** 有命令在运行（shell integration 的 OSC 133 C…D，或非 shell 程序）。 */
  commandRunning: boolean;
  /** 当前目录（初始 cwd，由 OSC 7 更新）。 */
  cwd: string;
}

/** 会话选项。 */
export interface SessionOptions {
  key: string;
  cwd: string;
  /** 上一次会话的后端 PTY id；重新接入而不是新开。 */
  attachTerminalId?: TerminalId | null;
  onChange: (key: string, snapshot: SessionSnapshot) => void;
  onFocus: (key: string) => void;
  /** shell 退出（打印退出信息之后）。 */
  onExit?: (key: string) => void;
  /**
   * 用外部程序 / SSH 代替默认 shell（`terminal.runCommand`）。
   * `spawn` 给出时由它开 PTY（SSH 会话走桌面命令 `ssh_open_terminal`）。
   */
  command?: {
    program: string;
    args: string[];
    keepOpen?: boolean;
    ssh?: boolean;
    spawn?: (cols: number, rows: number, output: Channel<string>) => Promise<TerminalInfo>;
    /** 该 PTY 由桌面进程持有（SSH）：输入、尺寸与关闭都发往桌面。 */
    desktopPty?: boolean;
  };
}

/** 销毁会话时对 PTY 做什么：true 结束它，false 让它继续运行。 */
export type Dispose = boolean;

/** 光标形状映射（IDEA 设置 → xterm）。 */
const CURSOR: Record<string, "block" | "underline" | "bar"> = {
  block: "block",
  underline: "underline",
  bar: "bar",
};

/** 编辑器字体（Editor › Font），terminal 设为「同编辑器」时使用。 */
function editorFont(): EditorFont | undefined {
  const editor = useProject.getState().settings?.editor;
  if (!editor) return undefined;
  return {
    fontFamily: editor.fontFamily,
    fontSize: editor.fontSize ?? undefined,
    lineHeight: editor.lineHeight ?? undefined,
    fallbackFont: editor.fallbackFont,
    fontWeight: editor.fontWeight,
    boldFontWeight: editor.boldFontWeight,
  };
}

/** OSC 133（shell integration）：C = 命令开始，D;<status> = 命令结束。 */
const OSC_SHELL_INTEGRATION = 133;
/** OSC 7：shell 回报当前目录。 */
const OSC_CWD = 7;
/** 选中复制防抖：拖动选区时避免频繁写剪贴板。 */
const SELECTION_COPY_DELAY_MS = 50;

function endPty(id: TerminalId, how: Dispose, desktop = false) {
  if (!how) return;
  if (desktop) {
    void callDesktop("term_kill", { id }).catch(() => {});
    return;
  }
  void commands.termKill(id).catch(() => {});
}

export class TerminalSession {
  readonly key: string;
  readonly host: HTMLDivElement;
  readonly term: Terminal;
  private readonly fitAddon = new FitAddon();
  private opts: SessionOptions;
  private snapshot: SessionSnapshot;
  private ptyId: TerminalId | null = null;
  private opened = false;
  private disposed = false;
  private onDispose: Dispose = true;
  private disposables: IDisposable[] = [];
  private resizeObserver: ResizeObserver | null = null;
  private pendingInput = "";
  private queuedWrite: { pty: TerminalId; data: string } | null = null;
  private writing = false;
  private lastSize = { cols: 0, rows: 0 };
  /** 重启时递增，忽略上一代 PTY 的迟到输出。 */
  private generation = 0;
  private selectionCopyTimer: ReturnType<typeof setTimeout> | undefined;
  private selectionCopyPending: Promise<void> | null = null;

  constructor(opts: SessionOptions) {
    this.opts = opts;
    this.key = opts.key;
    this.snapshot = {
      status: "idle",
      exitCode: null,
      terminalId: opts.attachTerminalId ?? null,
      title: "Local",
      appTitle: null,
      commandRunning: false,
      cwd: opts.cwd,
    };

    // 宿主元素脱离 React 持有：工具窗口隐藏或重挂载时会话不丢 DOM。
    this.host = document.createElement("div");
    this.host.className = "gitidea-terminal-host";
    this.host.dataset.terminalSession = opts.key;
    this.host.style.width = "100%";
    this.host.style.height = "100%";

    const settings = workflowSettings().terminal;
    const font = terminalFont(settings, editorFont());
    this.term = createXterm({
      ...windowsPtyOptions(),
      fontFamily: font.family,
      fontSize: font.size,
      lineHeight: font.lineHeight,
      letterSpacing: font.letterSpacing,
      fontWeight: font.weight,
      fontWeightBold: font.boldWeight,
      cursorBlink: settings.cursorBlink,
      cursorStyle: CURSOR[settings.cursorShape] ?? "block",
      cursorWidth: 2,
      cursorInactiveStyle: "outline",
      scrollback: 10_000,
      macOptionIsMeta: settings.optionAsMeta,
      macOptionClickForcesSelection: true,
      rightClickSelectsWord: false,
      drawBoldTextInBrightColors: false,
      smoothScrollDuration: 0,
      scrollbar: { width: 10 },
      theme: readTerminalTheme(),
    });
    this.term.loadAddon(this.fitAddon);

    this.disposables.push(
      watchWindowsPty(this.term),
      this.term.onData((data) => this.fromTerminal(data)),
      this.term.onBinary((data) => this.input(data)),
      this.term.onSelectionChange(() => this.scheduleSelectionCopy()),
      this.term.onTitleChange((title) => this.update({ appTitle: title.trim() || null })),
      this.term.parser.registerOscHandler(OSC_CWD, (data) => {
        const cwd = osc7Directory(data);
        if (cwd) this.update({ cwd });
        return true;
      }),
      this.term.parser.registerOscHandler(OSC_SHELL_INTEGRATION, (data) => {
        if (data === "C") {
          this.update({ commandRunning: true });
        } else if (data === "D" || data.startsWith("D;")) {
          this.update({ commandRunning: false });
        }
        return true;
      }),
      registerFontZoom(this.host, (delta) => this.setFontZoom(this.fontZoom + delta)),
    );
    this.term.open(this.host);
    remeasureWhenFontsLoad(
      this.term,
      font,
      () => !this.disposed,
      () => this.fit(),
    );
    this.term.onResize(({ cols, rows }) => this.resizePty(cols, rows));
    this.mountResizeObserver();
  }

  /** 当前快照。 */
  get snapshotValue(): SessionSnapshot {
    return this.snapshot;
  }

  get terminalId(): TerminalId | null {
    return this.ptyId;
  }

  private fontZoom = 0;

  private update(patch: Partial<SessionSnapshot>) {
    this.snapshot = { ...this.snapshot, ...patch };
    this.opts.onChange(this.key, this.snapshot);
  }

  /** 把宿主元素放进面板容器并 fit。 */
  attachTo(container: HTMLElement) {
    if (this.host.parentElement !== container) container.appendChild(this.host);
    this.opened = true;
    this.fit();
  }

  /** 面板容器已给宿主尺寸：重新测量并通知 PTY 新列行数。 */
  fit() {
    if (this.disposed || !this.opened) return;
    if (!this.host.clientWidth || !this.host.clientHeight) return;
    try {
      this.fitAddon.fit();
    } catch {
      /* 面板尚无尺寸时 fit 可能抛错：忽略，等下次 resize */
    }
    // 首次获得尺寸才启动 PTY：xterm 在 0×0 下量不出列行数，提前 spawn 会得到坏尺寸。
    if (this.snapshot.status === "idle") void this.start();
    else this.resizePty(this.term.cols, this.term.rows);
  }

  focus() {
    this.term.focus();
  }

  /** 选区变化后延迟写入剪贴板；选区被清空时取消待写入。 */
  private scheduleSelectionCopy() {
    this.cancelSelectionCopy();
    if (this.disposed || !this.term.getSelection()) return;
    this.selectionCopyTimer = setTimeout(() => {
      this.selectionCopyTimer = undefined;
      if (!this.disposed) this.copySelection();
    }, SELECTION_COPY_DELAY_MS);
  }

  private cancelSelectionCopy() {
    if (this.selectionCopyTimer === undefined) return;
    clearTimeout(this.selectionCopyTimer);
    this.selectionCopyTimer = undefined;
  }

  /** 立即把当前选区写入剪贴板；没有选区时返回 null。 */
  copySelection(): string | null {
    this.cancelSelectionCopy();
    if (this.disposed) return null;
    const text = this.term.getSelection();
    if (!text) return null;
    const write = writeClipboardText(text).catch(() => {});
    this.selectionCopyPending = write;
    void write.then(() => {
      if (this.selectionCopyPending === write) this.selectionCopyPending = null;
    });
    return text;
  }

  /** 读取剪贴板前先落盘待复制的选区，避免右键拿到旧内容。 */
  async flushSelectionCopy(): Promise<void> {
    if (this.selectionCopyTimer !== undefined) this.copySelection();
    await this.selectionCopyPending;
  }

  /** 把剪贴板文本送进 PTY；换行与括号粘贴由 xterm 处理。 */
  pasteText(text: string) {
    if (this.disposed || !text) return;
    this.term.paste(text);
  }

  private resizePty(cols: number, rows: number) {
    if (this.disposed || this.ptyId === null) return;
    if (cols < 2 || rows < 1) return;
    if (this.lastSize.cols === cols && this.lastSize.rows === rows) return;
    this.lastSize = { cols, rows };
    void this.callPty("term_resize", () => commands.termResize(this.ptyId!, cols, rows), {
      id: this.ptyId,
      cols,
      rows,
    });
  }

  /** 该 PTY 是否由桌面进程持有（SSH 会话）：输入、尺寸与关闭都走桌面命令。 */
  private get desktopPty(): boolean {
    return this.opts.command?.desktopPty === true;
  }

  /** PTY 操作分派：桌面持有的 PTY 走 `callDesktop`，本地 PTY 走绑定命令。 */
  private callPty<T>(desktopCommand: string, local: () => Promise<T>, args: Record<string, unknown>): Promise<T> {
    if (!this.desktopPty) return local();
    return callDesktop<T>(desktopCommand, args);
  }

  private ptyCols() {
    return Math.max(2, this.term.cols);
  }

  private ptyRows() {
    return Math.max(1, this.term.rows);
  }

  /** 用当前行列数启动 / 接入 PTY。 */
  async start() {
    if (this.disposed || this.snapshot.status === "starting" || this.snapshot.status === "running") return;
    const generation = ++this.generation;
    this.pendingInput = "";
    const cols = this.ptyCols();
    const rows = this.ptyRows();
    this.lastSize = this.opened ? { cols, rows } : { cols: 0, rows: 0 };
    this.update({ status: "starting", exitCode: null, appTitle: null, commandRunning: false });

    if (!isTauri()) {
      this.term.writeln("\x1b[2mTerminal is unavailable outside the desktop app.\x1b[0m");
      this.update({ status: "error" });
      return;
    }

    const channel = new Channel<string>();
    channel.onmessage = (chunk) => {
      if (generation === this.generation && !this.disposed) this.term.write(chunk);
    };

    // 先尝试接回已有 PTY（恢复的标签页、同项目的其它窗口）。
    const attachId = this.opts.attachTerminalId ?? null;
    if (attachId !== null) {
      this.opts.attachTerminalId = null;
      try {
        const attachCols = this.opened ? cols : 0;
        const attachRows = this.opened ? rows : 0;
        const attached = await commands.termAttach(attachId, attachCols, attachRows, channel).then((r) => {
          if (r.status === "error")
            throw new Error(typeof r.error === "string" ? r.error : (r.error?.message ?? "attach failed"));
          return r.data;
        });
        if (this.disposed || generation !== this.generation) {
          if (this.disposed) endPty(attachId, this.onDispose, this.desktopPty);
          return;
        }
        this.ptyId = attached.session.id;
        if (attached.buffered) this.term.write(attached.buffered);
        this.update({
          terminalId: attached.session.id,
          status: "running",
          title: attached.session.title || "Local",
          cwd: attached.session.cwd || this.snapshot.cwd,
          appTitle: attached.session.appTitle ?? this.snapshot.appTitle,
          commandRunning: attached.session.commandRunning,
        });
        if (this.opened && (attachCols === 0 || this.term.cols !== attachCols || this.term.rows !== attachRows)) {
          this.resizePty(this.ptyCols(), this.ptyRows());
        }
        this.flushPendingInput();
        return;
      } catch {
        if (this.disposed || generation !== this.generation) return;
        // 接回失败：继续新开一个 shell。
      }
    }

    try {
      const settings = workflowSettings().terminal;
      const custom = this.opts.command;
      const info = custom?.spawn
        ? await custom.spawn(cols, rows, channel)
        : await commands
            .termSpawn(
              {
                cwd: this.opts.cwd,
                shell: settings.shellPath.trim() || null,
                args: [],
                env: { ...settings.env },
                cols,
                rows,
                shellIntegration: settings.shellIntegration,
              },
              channel,
            )
            .then((r) => {
              if (r.status === "error")
                throw new Error(typeof r.error === "string" ? r.error : (r.error?.message ?? "spawn failed"));
              return r.data;
            });
      if (this.disposed || generation !== this.generation) {
        if (!this.disposed) endPty(info.id, true, this.desktopPty);
        else endPty(info.id, this.onDispose, this.desktopPty);
        return;
      }
      this.ptyId = info.id;
      this.update({ terminalId: info.id, status: "running", title: info.title || "Local" });
      if (this.term.cols !== cols || this.term.rows !== rows) this.resizePty(this.ptyCols(), this.ptyRows());
      this.flushPendingInput();
    } catch (e) {
      this.pendingInput = "";
      this.term.writeln(`\x1b[31mFailed to start terminal: ${e instanceof Error ? e.message : String(e)}\x1b[0m`);
      this.update({ terminalId: null, status: "error", commandRunning: false });
    }
  }

  /** 会话是否正在运行命令（供关闭前确认）：先问后端，失败时退回本地快照。 */
  async isBusy(): Promise<boolean> {
    if (this.ptyId === null) return false;
    try {
      if (this.desktopPty) return await callDesktop<boolean>("term_is_busy", { id: this.ptyId });
      const r = await commands.termIsBusy(this.ptyId);
      if (r.status === "error") return this.snapshot.commandRunning;
      return r.data;
    } catch {
      return this.snapshot.commandRunning;
    }
  }

  /** 重启：结束旧 PTY 后重新启动。 */
  restart() {
    if (this.disposed) return;
    const old = this.ptyId;
    this.ptyId = null;
    if (old !== null) endPty(old, this.onDispose, this.desktopPty);
    this.term.reset();
    this.update({ status: "idle", exitCode: null });
    void this.start();
  }

  /** 发送输入到 PTY；尚未启动时先缓存。 */
  input(data: string) {
    if (!data) return;
    const status = this.snapshot.status;
    if (status === "exited" || status === "error") {
      if (data === "\r" || data === "\x1b\r") this.restart();
      return;
    }
    if (this.ptyId === null) {
      this.pendingInput += data;
      return;
    }
    this.write(this.ptyId, data);
  }

  /** xterm 通过 onData 送来的键盘输入（忽略已退出的会话）。 */
  private fromTerminal(data: string) {
    if (this.snapshot.status === "running" || this.snapshot.status === "starting") this.input(data);
  }

  /** 同一时间只发一次写；排队中的写按顺序合并后发出。 */
  private write(pty: TerminalId, data: string) {
    if (this.writing) {
      this.queuedWrite = this.queuedWrite?.pty === pty ? { pty, data: this.queuedWrite.data + data } : { pty, data };
      return;
    }
    this.writing = true;
    void this.callPty("term_write", () => commands.termWrite(pty, data), { id: pty, data })
      .catch((error) => {
        notifications().notify({
          level: "error",
          title: tx("Cannot write to terminal"),
          body: error instanceof Error ? tx(error.message) : String(error),
        });
      })
      .finally(() => {
        this.writing = false;
        const next = this.queuedWrite;
        this.queuedWrite = null;
        if (next && next.pty === this.ptyId) this.write(next.pty, next.data);
      });
  }

  private flushPendingInput() {
    const queued = this.pendingInput;
    this.pendingInput = "";
    if (queued && this.ptyId !== null) this.input(queued);
  }

  /** 清空终端缓冲区（保留当前提示符）。 */
  clear() {
    this.term.clear();
  }

  /** 后端 shell 退出：打印退出信息并更新快照。 */
  exited(code: number | null) {
    if (this.disposed) return;
    this.update({ status: "exited", exitCode: code, commandRunning: false });
    const closeOnExit = workflowSettings().terminal.closeOnExit;
    if (closeOnExit) this.opts.onExit?.(this.key);
  }

  /** 会话所在面板是否可见：用于调整尺寸与焦点。 */
  setVisible(visible: boolean) {
    if (visible) {
      this.opened = true;
      this.fit();
    } else {
      this.opened = false;
    }
  }

  private mountResizeObserver() {
    if (typeof ResizeObserver === "undefined") return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    this.resizeObserver = new ResizeObserver(() => {
      if (timer !== undefined) clearTimeout(timer);
      timer = setTimeout(() => this.fit(), 30);
    });
    this.resizeObserver.observe(this.host);
  }

  private setFontZoom(zoom: number) {
    this.fontZoom = zoom;
    const settings = workflowSettings().terminal;
    const base = terminalFont(settings, editorFont());
    this.term.options.fontSize = Math.max(6, base.size + zoom);
    this.fit();
  }

  /** 主题切换后重新应用 xterm 主题。 */
  applyTheme() {
    this.term.options.theme = readTerminalTheme();
  }

  /** 设置或字体变化后重新应用字体 / 尺寸。 */
  applySettings() {
    const settings = workflowSettings().terminal;
    const font = terminalFont(settings, editorFont());
    this.term.options.fontFamily = font.family;
    this.term.options.fontSize = Math.max(6, font.size + this.fontZoom);
    this.term.options.lineHeight = font.lineHeight;
    this.term.options.letterSpacing = font.letterSpacing;
    this.term.options.cursorBlink = settings.cursorBlink;
    this.term.options.cursorStyle = CURSOR[settings.cursorShape] ?? "block";
    this.term.options.theme = readTerminalTheme();
    this.fit();
  }

  /** 销毁会话；参数决定 PTY 是否一并结束。 */
  dispose(how: Dispose = true) {
    if (this.disposed) return;
    this.disposed = true;
    this.onDispose = how;
    this.generation++;
    this.cancelSelectionCopy();
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    if (this.ptyId !== null) endPty(this.ptyId, how, this.desktopPty);
    this.ptyId = null;
    for (const d of this.disposables.splice(0)) {
      try {
        d.dispose();
      } catch {
        /* 已释放的 addon 可能抛错：忽略 */
      }
    }
    try {
      this.term.dispose();
    } catch {
      /* 已释放 */
    }
    this.host.remove();
  }
}

/** Windows 上的 ConPTY 选项；其它平台为空。 */
function windowsPtyOptions() {
  const info = usePlatform.getState();
  if (info.os !== "windows") return {};
  return {
    windowsPty: { backend: "conpty" as const, buildNumber: info.windowsBuildNumber ?? undefined },
    reflowCursorLine: info.windowsBuildNumber !== null && info.windowsBuildNumber >= 21376,
  };
}

/** 应用信息晚到时更新 ConPTY 选项（恢复的标签页可能在 appInfo 之前构造）。 */
function watchWindowsPty(term: Terminal): IDisposable {
  const unsubscribe = usePlatform.subscribe((next, previous) => {
    if (next.os !== previous.os || next.windowsBuildNumber !== previous.windowsBuildNumber) {
      const options = windowsPtyOptions();
      term.options.windowsPty = options.windowsPty ?? {};
      term.options.reflowCursorLine = options.reflowCursorLine ?? false;
    }
  });
  return { dispose: unsubscribe };
}

/** 字体缩放表面：交给 workbench 的字体缩放动作（Ctrl+滚轮）。 */
function registerFontZoom(host: Element, step: (delta: number) => void): IDisposable {
  try {
    const off = registerFontZoomSurface(host, step);
    return { dispose: off };
  } catch {
    return { dispose: () => {} };
  }
}

/** 解析 OSC 7 的 file://host/path，返回路径或 null。 */
function osc7Directory(data: string): string | null {
  const m = /^file:\/\/[^/]*(\/.*)$/.exec(data.trim());
  if (!m) return null;
  try {
    return decodeURIComponent(m[1]!);
  } catch {
    return m[1]!;
  }
}
