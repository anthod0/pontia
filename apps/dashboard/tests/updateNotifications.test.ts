import { render, screen, within } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import UpdateNotifications from "../src/modes/public/UpdateNotifications.svelte";
import { DeviceUpdate } from "../src/modes/public/deviceUpdate.svelte";
import { languagePreference } from "../src/lib/i18n";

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

afterEach(() => languagePreference.set("system"));

test.each([
  ["en", "Changelog", "/changelog"],
  ["ja", "変更履歴", "/ja/changelog"],
  ["zh-CN", "更新日志", "/zh-Hans/changelog"],
] as const)("opens the update confirmation with the %s changelog", async (locale, label, path) => {
  languagePreference.set(locale);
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
  const link = within(dialog).getByRole("link", { name: label });
  expect(link).toHaveAttribute("href", `https://pontia.dev${path}`);
  expect(link).toHaveAttribute("target", "_blank");
  expect(link).toHaveAttribute("rel", "noopener noreferrer");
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
