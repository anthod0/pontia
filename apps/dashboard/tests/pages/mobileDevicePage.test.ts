import { render, screen, within } from "@testing-library/svelte";
import { expect, test } from "vitest";
import MobileDeviceHarness from "./MobileDeviceHarness.svelte";

test("shows the local Dashboard build in About Pontia", () => {
  render(MobileDeviceHarness);
  const about = within(screen.getByRole("region", { name: "About Pontia" }));
  expect(about.getByRole("definition")).toHaveTextContent(import.meta.env.VITE_PONTIA_VERSION);
  expect(about.queryByRole("button")).toBeNull();
});
