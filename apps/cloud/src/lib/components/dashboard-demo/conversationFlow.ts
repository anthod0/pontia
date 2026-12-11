import { SvelteMap } from "svelte/reactivity";
import type { Message, Conversation } from "./mockData";

export class ConversationFlow {
  private progress = new SvelteMap<Conversation, number>();

  private marks = {
    Todo: new SvelteMap<Message, boolean>(),
    Bookmarks: new SvelteMap<Message, boolean>(),
  };

  hasMark(message: Message, mark: NonNullable<Message["mark"]>) {
    return this.marks[mark].get(message) ?? message.mark === mark;
  }

  toggleMark(message: Message, mark: NonNullable<Message["mark"]>) {
    this.marks[mark].set(message, !this.hasMark(message, mark));
  }

  saved(conversation: Conversation, mark: NonNullable<Message["mark"]>) {
    const scope =
      conversation.kind === "Bot" ? [conversation, ...conversation.topics] : [conversation];
    return scope.flatMap((thread) =>
      this.view(thread).messages.flatMap((message, index) =>
        this.hasMark(message, mark) ? [{ thread, message, index }] : [],
      ),
    );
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
