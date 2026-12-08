import { page } from "$app/state";
import { isMobileShell } from "$lib/hooks/shellMode.svelte";
import { goto } from "$app/navigation";
import { dashboardPath } from "$lib/dashboardRoutes";
import { supportedPanelTab } from "$lib/sidePanelQuery";

export {
  dashboardPath,
  dashboardRelativePath,
  dashboardScope,
  routeParam,
} from "$lib/dashboardRoutes";

export async function navigate(
  path: string,
  query?: Record<string, string | null | undefined>,
  options: {
    replaceState?: boolean;
    scope?: string;
    preserveSidePanel?: boolean;
    deviceSwitch?: boolean;
  } = {},
): Promise<void> {
  const { scope, preserveSidePanel, deviceSwitch, ...navigationOptions } = options;
  const target =
    scope === undefined ? dashboardPath(path) : `${scope}${path === "/" ? "" : path}` || "/";
  const url = new URL(target, window.location.origin);
  if (deviceSwitch) url.hash = window.location.hash;
  for (const [key, value] of Object.entries(query ?? {})) {
    if (value != null) url.searchParams.set(key, value);
  }
  const panel = preserveSidePanel
    ? supportedPanelTab(path, page.url.searchParams.get("panel"))
    : null;
  if (panel) url.searchParams.set("panel", panel);
  const state: App.PageState = {};
  if (isMobileShell()) state.mobileBack = !options.replaceState || page.state.mobileBack;
  if (deviceSwitch) state.deviceSwitch = true;
  await goto(
    `${url.pathname}${url.search}${url.hash}`,
    Object.keys(state).length ? { ...navigationOptions, state } : navigationOptions,
  );
  window.dispatchEvent(new PopStateEvent("popstate"));
}
