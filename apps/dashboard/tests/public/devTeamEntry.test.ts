import "../shallowRouting";
import { languagePreference } from "$lib/i18n";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, expect, onTestFinished, test, vi } from "vitest";
import * as host from "../../src/device/hostContext";
import * as cowork from "../../src/features/cowork/context";
import DevTeamEntry from "../../src/features/cowork/DevTeamEntry.svelte";

function entry(mode: host.DashboardHost["mode"], enabled: boolean, mobile = false) {
  vi.spyOn(host, "useDashboardHost").mockReturnValue({ mode } as host.DashboardHost);
  vi.spyOn(cowork, "useCowork").mockReturnValue({ enabled } as ReturnType<typeof cowork.useCowork>);
  render(DevTeamEntry, { mobile });
}

afterEach(() => vi.restoreAllMocks());

test.each([false, true])(
  "shows the public invite and opens its preview (mobile=%s)",
  async (mobile) => {
    languagePreference.set("ja");
    onTestFinished(() => languagePreference.set("system"));
    entry("public", true, mobile);
    expect(screen.getByText("Pontia Dev Team")).toBeTruthy();
    expect(screen.getByText(mobile ? "Public team" : "Public")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Join in" }));
    expect(location.pathname).toBe("/teams/join/YDMyARkK5B");
  },
);

test.each([
  ["local", true],
  ["public", false],
] as const)("hides the invite for %s mode with Cowork enabled=%s", (mode, enabled) => {
  entry(mode, enabled);
  expect(screen.queryByText("Pontia Dev Team")).toBeNull();
  expect(screen.queryByRole("button", { name: "Join in" })).toBeNull();
});
