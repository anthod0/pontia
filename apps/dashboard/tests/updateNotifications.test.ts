import { render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { beforeEach, expect, test, vi } from "vitest";
import UpdateNotifications from "../src/modes/public/UpdateNotifications.svelte";
import { DeviceUpdate } from "../src/modes/public/deviceUpdate.svelte";

const { toast } = vi.hoisted(() => ({
  toast: Object.assign(vi.fn(), {
    dismiss: vi.fn(),
    error: vi.fn(),
    loading: vi.fn(),
    warning: vi.fn(),
  }),
}));

vi.mock("svelte-sonner", () => ({ toast }));
vi.mock("../src/lib/githubStar.svelte", () => ({ suppressStarPrompt: vi.fn() }));

beforeEach(() => vi.clearAllMocks());

test("opens an update confirmation with an impact description from the available update toast", async () => {
  const update = new DeviceUpdate("available-update");
  update.version = "0.0.0";
  update.canUpdate = true;
  render(UpdateNotifications, { update, online: true });
  await tick();

  expect(toast.warning).toHaveBeenCalledOnce();
  const options = toast.warning.mock.lastCall?.[1] as {
    action: { onClick: (event: MouseEvent) => void };
  };
  options.action.onClick(new MouseEvent("click"));

  const dialog = await screen.findByRole("alertdialog");
  const descriptionId = dialog.getAttribute("aria-describedby");
  expect(descriptionId).toBeTruthy();
  expect(document.getElementById(descriptionId!)).not.toBeEmptyDOMElement();
});

test("keeps update progress visible in a persistent loading toast", async () => {
  const update = new DeviceUpdate("pending-update");
  update.pendingTarget = "1.2.3";
  update.phase = "installing";
  render(UpdateNotifications, { update, online: true });
  await tick();

  expect(toast.loading).toHaveBeenCalledWith(
    expect.any(String),
    expect.objectContaining({ duration: Infinity }),
  );
  expect(toast.warning).not.toHaveBeenCalled();
});
