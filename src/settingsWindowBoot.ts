import type { ComponentType } from "react";
import { installLocaleSync } from "./features/app/locale";
import { activateSettingsWindow } from "./features/settings/settingsWindow";
import { SettingsWindow } from "./features/settings/window/SettingsWindow";
import { activateSettingsPages as vcsPages } from "./features/vcs/settingsPages";
import { activateList } from "./windowBoot";

/**
 * Native Settings window of project window `parent`: only the settings pages
 * (no workbench, project services, CodeMirror editors or tool windows).
 */
export function bootSettingsWindow(parent: string): ComponentType {
  activateList("settings pages", [
    ["locale", installLocaleSync],
    ["settings", () => activateSettingsWindow(parent)],
    ["vcs", vcsPages],
  ]);
  return SettingsWindow;
}
