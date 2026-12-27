import { derived, readable } from "svelte/store";
import { dashboardRelativePath } from "$lib/dashboardRoutes";
import { isSettingsPath, settingsSection } from "../../components/settings/sections";

const currentPath = readable<string>(undefined, (set) => {
  const update = () => set(dashboardRelativePath());
  const afterClick = () => setTimeout(update, 0);
  update();
  window.addEventListener("popstate", update);
  window.addEventListener("click", afterClick);
  return () => {
    window.removeEventListener("popstate", update);
    window.removeEventListener("click", afterClick);
  };
});

export const desktopRoute = derived(currentPath, (path) => {
  return {
    path,
    chat:
      path === "/chat" ||
      path === "/" ||
      path === "/bot" ||
      path.startsWith("/chat/") ||
      /^\/bots\/[^/]+$/.test(path),
    settings: isSettingsPath(path),
    settingsTitle: settingsSection(path)?.label ?? ("settings.title" as const),
  };
});
