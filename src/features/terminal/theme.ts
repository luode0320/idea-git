/**
 * 终端主题与字体：从设计令牌（CSS 变量）读取，跟随当前主题。
 * 这是裁剪前 theme.ts 的最小版本，只保留内置终端面板需要的部分。
 */
import type { ITheme, Terminal } from "@xterm/xterm";
import { computedTokenColor, parseColor, type Rgba } from "@/platform/cssColor";
import { fontWeightOf } from "@/platform/editorSettings";
import {
  CJK_FALLBACK_FACES,
  LATIN_MONO_FALLBACK_FACES,
  fontsLoaded,
  monoStack,
  nerdFontFaces,
  quoteFontFamily,
  resolveMonoFont,
} from "@/platform/fonts";

/** 读取一个令牌的颜色；缺失或不可解析时用 fallback。 */
export type TokenReader = (name: string) => string;

const FALLBACK: Record<string, string> = {
  "--bg-app": "#0f1012",
  "--fg": "#b9bbc1",
  "--fg-strong": "#e2e3e6",
  "--fg-subtle": "#6d7076",
  "--accent": "#8fa5d6",
  "--control-off": "#3a3b3f",
};

/** 把 RGBA 变成 #rrggbb。 */
export function toHex([r, g, b]: Rgba): string {
  const h = (n: number) =>
    Math.round(Math.max(0, Math.min(255, n)))
      .toString(16)
      .padStart(2, "0");
  return `#${h(r)}${h(g)}${h(b)}`;
}

/** 线性混合：t = 0 取 a，t = 1 取 b。 */
export function mix(a: Rgba, b: Rgba, t: number): Rgba {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1];
}

/** 从文档根读取令牌，var()/color-mix() 通过计算样式解析。 */
export function documentTokenReader(): TokenReader {
  const root = document.documentElement;
  const style = getComputedStyle(root);
  return (name) => {
    const raw = style.getPropertyValue(name).trim();
    if (!raw || parseColor(raw)) return raw;
    return computedTokenColor(name, root);
  };
}

/** 由令牌构建 xterm 主题（16 色 + 背景/前景/光标/选区）。 */
export function buildTheme(read: TokenReader): ITheme {
  const color = (name: string, fallback = FALLBACK[name] ?? "#808080"): Rgba =>
    parseColor(read(name)) ?? parseColor(fallback)!;

  const bg = color("--bg-console", read("--bg-island") || read("--bg-app") || FALLBACK["--bg-app"]);
  const fg = color("--fg-editor", read("--fg") || FALLBACK["--fg"]);
  const strong = color("--fg-strong");
  const accent = color("--accent");
  const caret = color("--caret", toHex(accent));
  const selection = parseColor(read("--bg-editor-selection"));
  const ansi = (name: string, derived: () => Rgba): Rgba =>
    parseColor(read(`--terminal-ansi-${name}`)) ?? parseColor(read(`--ansi-${name}`)) ?? derived();

  const red = ansi("red", () => color("--danger", "#c97a6f"));
  const green = ansi("green", () => color("--success", "#8fae7e"));
  const yellow = ansi("yellow", () => color("--warning", "#c9a35f"));
  const blue = ansi("blue", () => color("--syn-keyword", "#8fa5d6"));
  const magenta = ansi("magenta", () => color("--syn-annotation", "#a89bc4"));
  const cyan = ansi("cyan", () => mix(blue, color("--syn-string", "#9fb88a"), 0.5));
  const black = ansi("black", () => color("--control-off"));
  const white = ansi("white", () => fg);
  const bright = (name: string, base: Rgba) => toHex(ansi(`bright-${name}`, () => mix(base, strong, 0.28)));

  return {
    background: toHex(bg),
    foreground: toHex(fg),
    cursor: toHex(caret),
    cursorAccent: toHex(bg),
    selectionBackground: toHex(selection ?? mix(bg, accent, 0.32)),
    selectionInactiveBackground: toHex(selection ? mix(bg, selection, 0.6) : mix(bg, accent, 0.18)),
    selectionForeground: undefined,
    overviewRulerBorder: toHex(bg),
    black: toHex(black),
    red: toHex(red),
    green: toHex(green),
    yellow: toHex(yellow),
    blue: toHex(blue),
    magenta: toHex(magenta),
    cyan: toHex(cyan),
    white: toHex(white),
    brightBlack: toHex(ansi("bright-black", () => color("--fg-subtle"))),
    brightRed: bright("red", red),
    brightGreen: bright("green", green),
    brightYellow: bright("yellow", yellow),
    brightBlue: bright("blue", blue),
    brightMagenta: bright("magenta", magenta),
    brightCyan: bright("cyan", cyan),
    brightWhite: toHex(ansi("bright-white", () => strong)),
  };
}

/** 当前主题的 xterm 主题。 */
export function readTerminalTheme(): ITheme {
  return buildTheme(documentTokenReader());
}

/** 终端字体设置（Settings › Tools › Terminal 的字体子集）。 */
export interface TerminalFontSettings {
  useEditorFont: boolean;
  fontFamily: string;
  fontSize: number;
  lineHeight: number;
  fallbackFontFamily: string;
  columnWidth: number;
}

/** 编辑器字体设置（Editor › Font）。 */
export interface EditorFont {
  fontFamily?: string;
  fontSize?: number;
  lineHeight?: number;
  fallbackFont?: string;
  fontWeight?: number;
  boldFontWeight?: number;
}

/** xterm 字体参数。 */
export interface TerminalFont {
  family: string;
  size: number;
  lineHeight: number;
  letterSpacing: number;
  weight: number;
  boldWeight: number;
}

/** Nerd Fonts 与通用回退字体排在 monospace 前，保证图标与 CJK 宽度一致。 */
function withNerdFonts(family: string): string {
  const latin = LATIN_MONO_FALLBACK_FACES.map(quoteFontFamily).join(", ");
  const cjk = CJK_FALLBACK_FACES.map(quoteFontFamily).join(", ");
  return `${family.replace(/,\s*monospace\s*$/i, "")}, ${nerdFontFaces().join(", ")}, ${latin}, ${cjk}, monospace`;
}

/** 把终端字体设置与编辑器字体合并成 xterm 可用的字体参数。 */
export function terminalFont(
  t: TerminalFontSettings,
  editor: EditorFont | undefined,
  base = monoStack(),
): TerminalFont {
  let weight = 400;
  let boldWeight = 700;
  const chosen = resolveMonoFont(t, editor, base);
  if (t.useEditorFont) {
    weight = fontWeightOf(editor?.fontWeight, weight);
    boldWeight = fontWeightOf(editor?.boldFontWeight, boldWeight);
  }
  const size = chosen.size;
  const letterSpacing = Math.round((t.columnWidth - 1) * size * 0.6 * 10) / 10;
  return {
    family: withNerdFonts(chosen.family),
    size,
    lineHeight: Math.max(1, t.lineHeight),
    letterSpacing,
    weight,
    boldWeight,
  };
}

/**
 * xterm 每次字体变化只测一次单元格；网页字体还在加载时会按替代字体量。
 * 字体加载完后重新测量（若会话仍存活），再回调 after（通常重新 fit）。
 */
export function remeasureWhenFontsLoad(term: Terminal, font: TerminalFont, alive: () => boolean, after: () => void) {
  void fontsLoaded(font.family, font.size).then(() => {
    if (!alive()) return;
    const o = term.options;
    if (o.fontFamily !== font.family) return;
    o.fontFamily = "monospace";
    o.fontFamily = font.family;
    after();
  });
}
