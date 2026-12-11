import { SvelteMap, SvelteSet } from "svelte/reactivity";
import { savedMessages, type Message, type Conversation } from "./mockData";

export class ConversationFlow {
  private progress = new SvelteMap<Conversation, number>();

  readonly clearedMarks = new SvelteSet<Message>();

  mark(message: Message) {
    return this.clearedMarks.has(message) ? undefined : message.mark;
  }

  saved(thread: Conversation, mark: NonNullable<Message["mark"]>) {
    return savedMessages(thread, mark).filter(({ message }) => !this.clearedMarks.has(message));
  }

  view(thread: Conversation) {
    const count = this.progress.get(thread) ?? 0;
    const turns = thread.turns.flatMap(({ prompt, reply }) => [prompt, reply]);
    const next = turns[count];
    return {
      messages: [...thread.messages, ...turns.slice(0, count)],
      prompt: next?.user ? next.text : "",
      pending: !!next && !next.user,
    };
  }

  async send(thread: Conversation, waitForReply: () => Promise<void>) {
    if (!this.view(thread).prompt) return;
    const count = this.progress.get(thread) ?? 0;
    this.progress.set(thread, count + 1);
    await waitForReply();
    this.progress.set(thread, count + 2);
  }
}
