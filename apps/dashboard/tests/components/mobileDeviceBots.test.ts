import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { expect, onTestFinished, test, vi } from "vitest";
import { DeviceRuntime } from "../../src/device/runtime";
import { testDevice } from "../deviceFixture";
import MobileBotsPage from "../../src/views/mobile/MobileBotsPage.svelte";

const goto = vi.hoisted(() => vi.fn());
vi.mock("$app/navigation", () => ({ goto }));
vi.mock("../../src/features/bots/mobileDirectory", () => ({
  useMobileDirectory: () => ({ bots: [], summaries: [] }),
}));
vi.mock("../../src/device/hostContext", async (original) => ({
  ...(await original<typeof import("../../src/device/hostContext")>()),
  useDashboardHost: () => host,
}));

const activeDevice = { handle: "home", name: "Home", state: "online", runtime: testDevice };
const remote = new DeviceRuntime("office", testDevice.access);
const host = {
  activeDevice,
  retryDevice: vi.fn(),
  devices: [
    activeDevice,
    { handle: "office", name: "Office", state: "online", runtime: remote },
    { handle: "air", name: "Air", state: "connecting" },
    { handle: "nas", name: "NAS", state: "offline" },
  ],
};

test("groups mobile Bots by device, retries offline devices and opens the owning chat", async () => {
  onTestFinished(() => remote.dispose());
  const bot = {
    bot_id: "a",
    name: "Writer",
    description: null,
    avatar_shape: "classic",
    avatar_color: "blue",
    client_type: "pi",
    client_key: "default",
    model: "test",
    reasoning_effort: null,
  } as const;
  vi.spyOn(remote.api, "listBots").mockResolvedValue([
    bot,
    { ...bot, bot_id: "b", name: "Reviewer" },
  ]);
  vi.spyOn(remote.api, "getBotMessages").mockResolvedValue({
    bot,
    entries: [],
    status: { kind: "idle" },
    main_open_todo_count: 0,
    open_todo_count: 0,
    generation_notice: null,
    notice_session_id: null,
    file_link_session: null,
    next_before: null,
  });
  vi.spyOn(remote.api, "listBotTopics").mockResolvedValue({ topics: [], next_before: null });
  const { container } = render(MobileBotsPage, { active: true, allDevices: true });
  expect(screen.getAllByRole("heading").map((h) => h.textContent)).toEqual([
    "Home",
    "Office",
    "Air",
    "NAS",
  ]);
  expect(screen.getByText("No Bots yet")).toBeVisible();
  expect(screen.getByText("Connecting")).toBeVisible();
  const nas = within(screen.getByRole("region", { name: "NAS" }));
  await fireEvent.click(nas.getByRole("button", { name: "Retry connection" }));
  expect(host.retryDevice).toHaveBeenCalledWith("nas");
  const office = within(screen.getByRole("region", { name: "Office" }));
  const reviewer = await office.findByRole("button", { name: "Reviewer" });
  expect(container.querySelectorAll(".border-b")).toHaveLength(1);
  expect(reviewer.closest(".border-b")).toBeNull();
  await fireEvent.click(reviewer);
  expect(goto).toHaveBeenCalledWith("/office/bots/b", expect.anything());
});
