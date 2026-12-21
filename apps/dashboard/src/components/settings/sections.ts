import type { MessageKey } from "$lib/i18n";
import type { Component } from "svelte";
import KeyboardIcon from "phosphor-svelte/lib/KeyboardIcon";
import KeyIcon from "phosphor-svelte/lib/KeyIcon";
import BooksIcon from "phosphor-svelte/lib/BooksIcon";
import FolderIcon from "phosphor-svelte/lib/FolderIcon";
import GearSixIcon from "phosphor-svelte/lib/GearSixIcon";
import SlidersHorizontalIcon from "phosphor-svelte/lib/SlidersHorizontalIcon";
import TerminalIcon from "phosphor-svelte/lib/TerminalIcon";

export type SettingsSection = {
  desktopOnly?: boolean;
  label: MessageKey;
  path: string;
  match: string[];
  icon: Component;
};

export const settingsSections: SettingsSection[] = [
  {
    label: "settings.common",
    path: "/settings/common",
    icon: GearSixIcon,
    match: ["/settings/common"],
  },
  {
    label: "settings.agentClients",
    path: "/settings/clients",
    icon: TerminalIcon,
    match: ["/settings/clients"],
  },
  {
    label: "profiles.title",
    path: "/settings/agent-profiles",
    icon: SlidersHorizontalIcon,
    match: ["/settings/agent-profiles"],
  },
  {
    label: "settings.workspaces",
    path: "/settings/workspaces",
    icon: FolderIcon,
    match: ["/settings/workspaces", "/workspaces"],
  },
  {
    label: "settings.memory",
    path: "/settings/memory",
    icon: BooksIcon,
    match: ["/settings/memory"],
  },
  {
    label: "settings.secrets",
    path: "/settings/secrets",
    icon: KeyIcon,
    match: ["/settings/secrets"],
  },
  {
    label: "settings.shortcuts",
    path: "/settings/shortcuts",
    match: ["/settings/shortcuts"],
    icon: KeyboardIcon,
    desktopOnly: true,
  },
];

export function isSettingsPath(path: string): boolean {
  return path === "/settings" || path.startsWith("/settings/");
}

export function isSettingsSectionActive(section: SettingsSection, path: string): boolean {
  return section.match.includes(path);
}
