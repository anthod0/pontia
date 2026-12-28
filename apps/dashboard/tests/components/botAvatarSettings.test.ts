import Toaster from "../../src/lib/components/ui/sonner/sonner.svelte";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import { testDevice } from "../deviceFixture";
import type { Bot } from "../../src/api/types";
import BotEditSheet from "../../src/components/bots/BotEditSheet.svelte";

afterEach(() => vi.restoreAllMocks());

const bot: Bot = {
  bot_id: "avatar-test",
  name: "Bot",
  description: null,
  avatar_shape: "cloud",
  avatar_color: "aqua",
  client_type: "pi",
  client_key: "default",
  model: "provider/model",
  reasoning_effort: null,
};

test("edits an avatar, retains the selection after a failed save, and saves it on retry", async () => {
  render(Toaster);
  const writeInstructions = vi.spyOn(testDevice.api, "saveBotInstructions");
  vi.spyOn(testDevice.api, "getBotInstructions").mockResolvedValue("# Existing rules\n");
  vi.spyOn(testDevice.api, "listBotClients").mockResolvedValue([
    { id: "pi", name: "Pi", client_type: "pi", client_key: "default" },
  ]);
  vi.spyOn(testDevice.api, "listAgentClientModels").mockResolvedValue({
    models: [{ id: "provider/model", name: "Test model" }],
    version: null,
    fetched_at: Date.now(),
    default_model: null,
  });
  const saved = { ...bot, avatar_shape: "onigiri", avatar_color: "indigo" } as const;
  const save = vi
    .spyOn(testDevice.api, "saveBot")
    .mockRejectedValueOnce(new Error("Offline"))
    .mockResolvedValue(saved);
  const onclose = vi.fn();
  render(BotEditSheet, { section: "profile", bot, onclose });
  expect(screen.getByRole("radio", { name: "Cloud" })).toBeChecked();
  expect(screen.getByRole("radio", { name: "Aqua" })).toBeChecked();
  await fireEvent.click(screen.getByRole("radio", { name: "Onigiri" }));
  await fireEvent.click(screen.getByRole("radio", { name: "Indigo" }));
  await fireEvent.click(screen.getByRole("radio", { name: "Indigo" }));
  const submit = screen.getByRole("button", { name: "Save" });
  expect(screen.getByRole("radio", { name: "Indigo" })).toBeChecked();
  await waitFor(() => expect(submit).toBeEnabled());
  await fireEvent.click(submit);
  await screen.findByRole("alert");
  expect(onclose).not.toHaveBeenCalled();
  await fireEvent.click(submit);
  await waitFor(() => expect(onclose).toHaveBeenCalledOnce());
  expect(writeInstructions).not.toHaveBeenCalled();
  expect(save).toHaveBeenLastCalledWith(
    {
      name: "Bot",
      description: null,
      client_type: "pi",
      client_key: "default",
      model: "provider/model",
      reasoning_effort: null,
      avatar_shape: "onigiri",
      avatar_color: "indigo",
    },
    "avatar-test",
  );
});
