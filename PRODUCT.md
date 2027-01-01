# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

The IDE is a Tauri desktop app for macOS, Windows and Linux. Its UI is a web frontend (React, CSS Modules) inside the system webview, with its own design language rather than each operating system's native one. Scope: this record covers the IDE application only.

## Users

- **Primary: JetBrains users who want something lighter.** They already know the IntelliJ IDEA keymap, tool windows and search-everything habits, and find IDEA heavy and slow. They work on local or remote Git repositories from the desktop, including remote development: reviewing changes, staging, committing, reading history and blame, branching, merging, rebasing, managing stashes, and pulling and pushing.
- **Secondary: people moving from VS Code or Eclipse.** Their keymaps are built in.

## Product Purpose

GitIDEA brings the IntelliJ IDEA way of working to a native app with a Rust core, focused on a Git workflow: an editor with diff and merge views, project tree, search, settings and viewers around the repository. Success means people who know the IDEA way of working can switch without relearning anything, and it opens, responds and quits much faster while using a fraction of the memory.

## Positioning

"The IDE you know, rebuilt in Rust." The habits are familiar (keymap, tool windows), the app is open source (Apache 2.0), and the product stays focused on Git operations and the editing surfaces that support them.

## Operating Context

- Long sessions in one desktop window: the editor in the middle, tool windows docked around it, and keyboard-first navigation through the keymap and actions.
- Local Git repositories opened from disk and remote development environments, with the Git tool window, commit dialog, log and diff views and the stash shelf as the main surfaces.
- Built-in themes: Islands Dark (the default), Islands Light, High Contrast, Solarized Light and Solarized Dark, with an option to follow the OS's light or dark mode. Users can import IntelliJ themes and `.icls` colour schemes.

## Capabilities and Constraints

Hard constraints future work must preserve:

1. The default keymap and interaction habits stay the same as IDEA's.
2. All user-visible text is written in English and must also have a Chinese translation, through the text catalog (`T`, translated `aria-label`).
3. WebKit floor is Safari 15.4 (macOS 12). No regex lookbehind or `v` flag, no import attributes, and no newer runtime APIs in startup code. `scripts/build/check-webkit.ts` enforces this.
4. Design tokens in `src/styles/tokens.css` are the theming contract. Components use tokens only and never colour literals. A new token needs a value for every theme variant.
5. Every user operation is an action with a stable id, reachable from the keyboard, not only by mouse.
6. No emoji as icons or decoration, in the UI or in user-visible text. Icons come from the `src/ui/icons.tsx` registry.
7. Performance (startup, memory, idle CPU) is the core selling point. UI work must not slow it down.

Other facts:

- UI is built from the primitives in `src/ui/` (Button, Dialog, Popup, Menu, List, Tree, Tabs and others). Workbench pieces come from contributions, not custom layout.

## Brand Commitments

- Name: GitIDEA. Edit the logo in `src/assets/gitidea-logo.svg`. Wordmarks are in `src-tauri/icons/source/` (`gitidea-wordmark.svg` and `gitidea-wordmark-dark.svg`, lettering-only variants of `gitidea-lettering.svg`).
- Not affiliated with JetBrains. IntelliJ IDEA is a trademark of JetBrains s.r.o.
- Voice is plain, short and factual. It states measurements with their conditions rather than superlatives.

## Evidence on Hand

- No testimonials, customer logos or user counts exist. Do not fabricate them.

## Product Principles

1. **Familiar first.** Existing IDEA habits must keep working. New behaviour must not break that muscle memory.
2. **Speed is a feature.** Every surface is judged by how much it costs in startup time, memory and responsiveness.
3. **Keyboard reachable.** If something can be done, it is an action that can be found and bound.
4. **Themeable by contract.** Visual decisions go through tokens that themes can rely on.

## Accessibility & Inclusion

- Use real `<button>` and `<input>` elements or the primitives that render them. Every icon-only button has a translated `aria-label`.
- Keep focus visible and predictable. Dialogs and popups return focus to where it came from.
- A dark high-contrast theme (`dark-hc`) ships and must be kept working.
