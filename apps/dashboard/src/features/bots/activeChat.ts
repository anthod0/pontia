import { getContext, setContext } from "svelte";
import { writable, type Writable } from "svelte/store";
import type { BotChatController } from "./botChat.svelte";
const key = Symbol("active bot chat");
export function provideActiveChat() {
  return setContext(key, writable<BotChatController | null>(null));
}
export function useActiveChat() {
  return getContext<Writable<BotChatController | null> | undefined>(key);
}
