import { createContext } from "svelte";
import { PersistedState } from "$lib/storage/persistedState.svelte";
import { CHAT_MIN_WIDTH, FILE_PREVIEW_MIN_WIDTH } from "../../components/chat/filePreviewWidth";

export const TOPIC_COLUMN_WIDTH = 256;

export function fitsTopicColumn(width: number, dockedPanel: boolean) {
  return width >= TOPIC_COLUMN_WIDTH + CHAT_MIN_WIDTH + (dockedPanel ? FILE_PREVIEW_MIN_WIDTH : 0);
}

export const [useTopicColumn, provideTopicColumn] = createContext<TopicColumn>();

export class TopicColumn {
  private preference = new PersistedState("pontia.topicColumnDetached", false, {
    parse: (value) => value === "true",
    stringify: String,
  });

  constructor(
    readonly fits: () => boolean,
    readonly botPage: () => boolean,
  ) {}

  get visible() {
    return this.preference.current && this.botPage() && this.fits();
  }
  setDetached(value: boolean) {
    this.preference.current = value;
  }
}
