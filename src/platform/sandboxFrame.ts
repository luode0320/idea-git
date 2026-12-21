/**
 * Shared sandboxed `<iframe sandbox="allow-scripts">` host URL, CSP, and theme
 * token projection (`src-tauri/src/plugin_web.rs`).
 */
import { resolveTokenColor, toRgb } from "./cssColor";

export const MDX_FRAME_CSP =
  "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:";

export const SANDBOX_FRAME_TAG = "gitidea-view";

export const MDX_FRAME_HOST_PATH = ".mdx-frame";

const SANDBOX_THEME_TOKENS = {
  "--gitidea-bg": "--bg-island",
  "--gitidea-bg-elevated": "--bg-elev",
  "--gitidea-bg-hover": "--bg-hover",
  "--gitidea-bg-selected": "--bg-tree-selected",
  "--gitidea-bg-input": "--bg-input",
  "--gitidea-fg": "--fg",
  "--gitidea-fg-strong": "--fg-strong",
  "--gitidea-fg-muted": "--fg-muted",
  "--gitidea-border": "--border",
  "--gitidea-accent": "--accent",
  "--gitidea-fg-on-accent": "--fg-on-accent",
  "--gitidea-link": "--link",
  "--gitidea-focus-ring": "--focus-ring",
  "--gitidea-danger": "--danger",
  "--gitidea-warning": "--warning",
  "--gitidea-success": "--success",
  "--gitidea-info": "--info",
  "--gitidea-change-added": "--gutter-added",
  "--gitidea-change-modified": "--gutter-modified",
  "--gitidea-change-deleted": "--gutter-deleted",
} as const;

const SANDBOX_FONT_TOKENS = {
  "--gitidea-font-ui": "--font-ui",
  "--gitidea-font-mono": "--font-mono",
  "--gitidea-font-size": "--fs-ui",
} as const;

export interface SandboxFrameTheme {
  dark: boolean;
  vars: Record<string, string>;
}

const safeCssValue = (v: string) => v.length <= 400 && !/[<>{};\\]/.test(v);

export function sandboxFrameUrl(path: string, windows = /windows/i.test(navigator.userAgent)): string {
  const encoded = path.split("/").map(encodeURIComponent).join("/");
  return windows ? `http://gitidea-plugin.localhost/${encoded}` : `gitidea-plugin://localhost/${encoded}`;
}

export function sandboxFrameTheme(root: HTMLElement = document.documentElement): SandboxFrameTheme {
  const vars: Record<string, string> = {};
  for (const [name, token] of Object.entries(SANDBOX_THEME_TOKENS)) {
    const c = resolveTokenColor(token, root);
    if (c) vars[name] = toRgb(c);
  }
  if (typeof getComputedStyle !== "undefined") {
    const css = getComputedStyle(root);
    for (const [name, token] of Object.entries(SANDBOX_FONT_TOKENS)) {
      const v = css.getPropertyValue(token).trim();
      if (v && safeCssValue(v)) vars[name] = v;
    }
  }
  return { dark: root.dataset.theme !== "light", vars };
}
