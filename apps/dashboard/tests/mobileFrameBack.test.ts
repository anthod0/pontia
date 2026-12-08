import "./shallowRouting";
import { pushState } from "$app/navigation";
import { base } from "$app/paths";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { expect, test } from "vitest";
import MobileBotTitlePlaceholder from "../src/views/mobile/bots/MobileBotTitlePlaceholder.svelte";
import MobileSettingsHost from "./components/layout/MobileSettingsHost.svelte";

test.each([
  ["/bots/review", "/bots"],
  ["/chat/session-1", "/todos"],
  ["/settings/clients", "/todos"],
])("back from %s after entering from Todos goes to %s", async (path, destination) => {
  pushState(base + "/todos", {});
  pushState(base + path, { mobileBack: true });
  render(MobileSettingsHost, { page: MobileBotTitlePlaceholder });

  await fireEvent.click(screen.getByRole("button", { name: "Back" }));

  await waitFor(() => expect(location.pathname).toBe(base + destination));
});

test.each([true, false])(
  "topic back opens the Bot stream with mobileBack=%s",
  async (mobileBack) => {
    pushState(base + "/todos", {});
    pushState(base + "/bots/review?topic=notes", { mobileBack });
    render(MobileSettingsHost, { page: MobileBotTitlePlaceholder });
    await fireEvent.click(screen.getByRole("button", { name: "Back" }));
    await waitFor(() => expect(location.pathname + location.search).toBe(base + "/bots/review"));
  },
);
