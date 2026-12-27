import { devicePages } from "../deviceNavigation";
import { settingsSection } from "../../components/settings/sections";
import type { MessageKey } from "$lib/i18n";
import ChatCircleIcon from "phosphor-svelte/lib/ChatCircleIcon";
import StackIcon from "phosphor-svelte/lib/StackIcon";
import ChatTeardropDotsIcon from "phosphor-svelte/lib/ChatTeardropDotsIcon";
import DesktopIcon from "phosphor-svelte/lib/DesktopIcon";

export const tabs = [
  { path: "/bots", label: "mobile.chats", icon: ChatCircleIcon },
  { path: "/sessions", label: "sessions.title", icon: StackIcon },
  { path: "/messages", label: "bots.messagesPanel", icon: ChatTeardropDotsIcon },
  { path: "/settings", label: "devices.device", icon: DesktopIcon },
] as const;

export function parentTab(path: string) {
  if (
    path.startsWith("/settings/") ||
    devicePages.some((page) => path === page.path || path.startsWith(page.path + "/"))
  )
    return "/settings";
  if (path === "/chat" || path.startsWith("/chat/")) return "/sessions";
  return "/bots";
}

export function mobilePage(path: string, search: URLSearchParams) {
  const botManagement = path === "/bots" && search.get("view") !== "list";
  const tab = botManagement ? undefined : tabs.find((tab) => tab.path === path);
  const triggerTitle =
    path === "/triggers/new"
      ? "trigger.new"
      : path === "/triggers" && search.has("edit")
        ? "trigger.edit"
        : undefined;
  const newChat = path === "/chat";
  const title: MessageKey =
    (botManagement ? "bots.title" : tab?.label) ??
    settingsSection(path)?.label ??
    triggerTitle ??
    devicePages.find((page) => page.path === path)?.label ??
    (newChat ? "nav.newChat" : path.startsWith("/chat/") ? "sessions.title" : "mobile.chats");
  return { tab, title, newChat, triggerForm: !!triggerTitle };
}
