import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, expect, test, vi } from "vitest";
import ScheduleEntry from "../src/features/schedules/ScheduleEntry.svelte";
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

test("the desktop schedule entry opens Schedules without loading the schedule list", async () => {
  const listSchedules = vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);
  render(AppSidebarHost);

  await new Promise((resolve) => window.setTimeout(resolve, 0));
  expect(listSchedules).not.toHaveBeenCalled();
  const schedules = screen.getByRole("button", { name: "Schedules" });
  const triggers = screen.getByRole("button", { name: "Triggers" });
  expect(schedules).toHaveTextContent(/^$/);
  expect(triggers).toHaveTextContent(/^$/);
  expect(triggers.closest("ul")).toBe(schedules.closest("ul"));
  expect(screen.getByRole("button", { name: "Settings" }).closest("ul")).not.toBe(
    schedules.closest("ul"),
  );

  await fireEvent.click(schedules);
  expect(mocks.navigate).toHaveBeenCalledWith("/schedules", undefined, { scope: undefined });
  await fireEvent.click(triggers);
  expect(mocks.navigate).toHaveBeenCalledWith("/triggers", undefined, { scope: undefined });
});

test("the desktop schedule entry keeps the selected device scope", async () => {
  render(AppSidebarHost, { scheduleHandle: "remote-device" });

  await fireEvent.click(screen.getByRole("button", { name: "Schedules" }));

  expect(mocks.navigate).toHaveBeenCalledWith("/schedules", undefined, {
    scope: "/remote-device",
  });
});

test("the desktop schedule entry is unavailable without a running device", () => {
  render(AppSidebarHost, { showSchedule: false });

  expect(screen.queryByRole("button", { name: "Schedules" })).not.toBeInTheDocument();
});

test("the mobile schedule entry opens Schedules without loading the schedule list", async () => {
  const listSchedules = vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);
  render(ScheduleEntry, { mobile: true });

  await new Promise((resolve) => window.setTimeout(resolve, 0));
  expect(listSchedules).not.toHaveBeenCalled();

  await fireEvent.click(screen.getByRole("button", { name: "Schedules" }));
  expect(mocks.navigate).toHaveBeenCalledWith("/schedules", undefined, { scope: undefined });
});

test("the Schedules page loads the list once across filter changes", async () => {
  const listSchedules = vi.spyOn(testDevice.api, "listSchedules").mockResolvedValue([]);

  render(SchedulesPage);

  await waitFor(() => expect(listSchedules).toHaveBeenCalledOnce());
  expect(screen.getByRole("button", { name: "All", pressed: true })).toBeInTheDocument();

  for (const name of ["Enabled", "Disabled", "All"]) {
    const filter = screen.getByRole("button", { name });
    await fireEvent.click(filter);
    expect(filter).toHaveAttribute("aria-pressed", "true");
  }
  expect(listSchedules).toHaveBeenCalledOnce();
});
