import "./shallowRouting";
import { page } from "$app/state";
import { testDevice } from "./deviceFixture";
import { translate } from "$lib/i18n";
import { pushState } from "$app/navigation";
import { base } from "$app/paths";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { expect, test, onTestFinished, vi } from "vitest";
import MobileBotTitlePlaceholder from "../src/views/mobile/bots/MobileBotTitlePlaceholder.svelte";
import MobileSettingsHost from "./components/layout/MobileSettingsHost.svelte";

test.each([
  ["/bots/review/manage", "/bots"],
  ["/bots/review", "/bots?view=list"],
  ["/chat/session-1", "/messages"],
  ["/settings/clients", "/messages"],
])("back from %s after entering from Messages goes to %s", async (path, destination) => {
  pushState(base + "/messages", {});
  pushState(base + path, { mobileBack: true });
  render(MobileSettingsHost, { page: MobileBotTitlePlaceholder });

  await fireEvent.click(screen.getByRole("button", { name: "Back" }));

  await waitFor(() => expect(location.pathname + location.search).toBe(base + destination));
});

test.each([true, false])(
  "topic back opens the Bot stream with mobileBack=%s",
  async (mobileBack) => {
    pushState(base + "/messages", {});
    pushState(base + "/bots/review?topic=notes", { mobileBack });
    render(MobileSettingsHost, { page: MobileBotTitlePlaceholder });
    await fireEvent.click(screen.getByRole("button", { name: "Back" }));
    await waitFor(() => expect(location.pathname + location.search).toBe(base + "/bots/review"));
  },
);

test.each([
  ["/bots", "bots.title", "/bots?view=list", "Back"],
  ["/settings/workspaces", "settings.workspaces", "/settings", "Back"],
  ["/apps", "mcp.title", "/settings", "Back"],
  ["/schedules", "schedule.title", "/settings", "Back"],
  ["/triggers", "trigger.title", "/settings", "Back"],
  ["/triggers/new", "trigger.new", "/triggers", "Close"],
  ["/triggers?edit&id=example", "trigger.edit", "/triggers?id=example", "Close"],
  ["/chat", "nav.newChat", "/sessions", "Close"],
] as const)(
  "direct entry to %s shows %s and returns to %s",
  async (path, title, destination, action) => {
    pushState(base + path, {});
    render(MobileSettingsHost, { page: MobileBotTitlePlaceholder });
    expect(screen.getByRole("heading", { name: translate(title) })).toBeVisible();
    await fireEvent.click(screen.getByRole("button", { name: action }));
    await waitFor(() => expect(location.pathname + location.search).toBe(base + destination));
  },
);

test("Agent chat slides the sessions list over a stationary, dimmed conversation only to the right", async () => {
  pushState(base + "/chat/session-1", {});
  const params = vi.spyOn(page, "params", "get").mockReturnValue({ sessionId: "session-1" });
  onTestFinished(() => params.mockRestore());
  const { container } = render(MobileSettingsHost, {
    page: MobileBotTitlePlaceholder,
    device: testDevice,
  });
  const [list, chat] = container.querySelectorAll("main");
  const panel = list.parentElement!;
  const shade = chat.nextElementSibling as HTMLElement;
  expect(panel).toHaveClass("-translate-x-full");
  expect(within(panel).getByRole("tab", { name: "Active", hidden: true })).toBeInTheDocument();
  const touches = (fraction: number) => ({
    touches: [{ clientX: innerWidth * fraction, clientY: 200 }],
  });
  await fireEvent.touchStart(chat, touches(0.75));
  await fireEvent.touchMove(chat, touches(0.25));
  expect(panel.style.translate).toBe("");
  await fireEvent.touchStart(chat, touches(0.25));
  await fireEvent.touchMove(chat, touches(0.75));
  expect(chat.style.translate).toBe("");
  expect(panel.style.translate).toBe("-50%");
  expect(shade.style.opacity).toBe("0.1");
});
