import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";
import DeviceNavigation from "../src/components/layout/DeviceNavigation.svelte";
import SchedulesPage from "../src/pages/SchedulesPage.svelte";
import AppSidebarHost from "./components/layout/AppSidebarHost.svelte";
import { testDevice } from "./deviceFixture";

const mocks = vi.hoisted(() => ({ navigate: vi.fn() }));

vi.mock("$lib/navigation", async (importOriginal) => ({
  ...(await importOriginal()),
  navigate: mocks.navigate,
}));

beforeEach(() => {
  vi.restoreAllMocks();
  window.history.pushState({}, "", "/dashboard");
  vi.clearAllMocks();
});

test.each(["Schedules", "Triggers"])("Automation opens %s on the selected device", async (name) => {
  render(AppSidebarHost, { deviceHandle: "remote-device" });
  const automation = screen.getByRole("button", { name: "Automation" });
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  await fireEvent.keyDown(automation, { key: "Enter" });
  await fireEvent.click(await screen.findByRole("menuitem", { name }));
  expect(mocks.navigate).toHaveBeenCalledWith("/" + name.toLowerCase(), undefined, {
    scope: "/remote-device",
  });
});

test("Apps opens directly in the selected device", async () => {
  render(AppSidebarHost, { deviceHandle: "remote-device" });
  const apps = screen.getByRole("button", { name: "Apps" });
  expect(apps.closest("ul")).toBe(screen.getByRole("button", { name: "Settings" }).closest("ul"));
  await fireEvent.click(apps);
  expect(mocks.navigate).toHaveBeenCalledWith("/apps", undefined, { scope: "/remote-device" });
});

test("device navigation is unavailable without a running device", () => {
  render(AppSidebarHost, { showDeviceNavigation: false });
  expect(screen.queryByRole("button", { name: "Automation" })).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Apps" })).not.toBeInTheDocument();
});

test("the mobile schedule entry opens Schedules without loading the schedule list", async () => {
  const listSchedules = vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);
  render(DeviceNavigation, { mobile: true });

  await new Promise((resolve) => window.setTimeout(resolve, 0));
  expect(listSchedules).not.toHaveBeenCalled();

  await fireEvent.click(screen.getByRole("button", { name: "Connect apps" }));
  expect(mocks.navigate).toHaveBeenCalledWith("/apps", undefined, { scope: undefined });
  await fireEvent.click(screen.getByRole("button", { name: "Schedules" }));
  expect(mocks.navigate).toHaveBeenCalledWith("/schedules", undefined, { scope: undefined });
});

test("the Schedules page loads the list once across filter changes", async () => {
  const listSchedules = vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);

  render(SchedulesPage);

  await waitFor(() => expect(listSchedules).toHaveBeenCalledOnce());
  expect(screen.getByRole("button", { name: "All 0", pressed: true })).toBeInTheDocument();

  for (const name of ["Enabled 0", "Disabled 0", "All 0"]) {
    const filter = screen.getByRole("button", { name });
    await fireEvent.click(filter);
    expect(filter).toHaveAttribute("aria-pressed", "true");
  }
  expect(listSchedules).toHaveBeenCalledOnce();
});
