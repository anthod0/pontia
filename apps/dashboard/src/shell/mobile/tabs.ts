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
    path === "/apps" ||
    path === "/workspaces" ||
    path.startsWith("/triggers") ||
    path === "/schedules"
  )
    return "/settings";
  if (path === "/chat" || path === "/new" || path.startsWith("/chat/")) return "/sessions";
  return "/bots";
}
