import { render, screen, within } from "@testing-library/svelte";
import { expect, test } from "vitest";
import MobileCommonSettings from "../../src/views/mobile/settings/MobileCommonSettings.svelte";
import CommonSettings from "$dashboard-mode/SettingsCommonPage.svelte";
import MobileDeviceHarness from "./MobileDeviceHarness.svelte";

test("shows the local Dashboard build in About Pontia", () => {
  render(MobileDeviceHarness);
  const about = within(screen.getByRole("region", { name: "About Pontia" }));
  expect(about.getByRole("definition")).toHaveTextContent(import.meta.env.VITE_PONTIA_VERSION);
  expect(about.queryByRole("button")).toBeNull();
});

test("keeps About Pontia in desktop Common settings only", () => {
  const desktop = render(MobileDeviceHarness, { page: CommonSettings });
  expect(screen.getByRole("region", { name: "About Pontia" })).toBeVisible();
  desktop.unmount();

  render(MobileDeviceHarness, { page: MobileCommonSettings });
  expect(screen.getByRole("region", { name: "Appearance" })).toBeVisible();
  expect(screen.queryByRole("region", { name: "About Pontia" })).toBeNull();
});
