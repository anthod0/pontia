import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { expect, test } from "vitest";
import { DeviceUpdate } from "../../src/modes/public/deviceUpdate.svelte";
import MobileDeviceHarness from "../pages/MobileDeviceHarness.svelte";

test("shows the selected device version and opens its update confirmation", async () => {
  const update = new DeviceUpdate("studio");
  update.version = "0.8.0";
  update.canUpdate = true;
  render(MobileDeviceHarness, { update });
  const about = within(screen.getByRole("region", { name: "About Pontia" }));
  const [dashboard, daemon] = about.getAllByRole("definition");
  expect(dashboard).toHaveTextContent(import.meta.env.VITE_PONTIA_VERSION);
  expect(daemon).toHaveTextContent("0.8.0");
  await userEvent.click(about.getByRole("button"));
  expect(update.confirming).toBe(true);
});

test("shows the pending target while the device updates", () => {
  const update = new DeviceUpdate("studio");
  update.pendingTarget = "0.9.0";
  render(MobileDeviceHarness, { update });
  const about = within(screen.getByRole("region", { name: "About Pontia" }));
  expect(about.getByRole("status")).toHaveTextContent("0.9.0");
  expect(about.queryByRole("button")).toBeNull();
});
