import type { RecentFile } from "$lib/botRecentFiles";
import type { DirectoryListing } from "../../api/sessionFiles";
import { getContext, setContext } from "svelte";
import type { DeviceRuntime } from "../../device/runtime";

export function messageSource(element: HTMLElement) {
  const row = element.closest<HTMLElement>("[data-bot-entry-id], [data-chat-message-id]");
  if (!row) return {};
  return {
    messageId: row.dataset.botEntryId ?? row.dataset.chatMessageId,
    botAttachment: element.closest("[data-bot-file-path]") ? true : undefined,
  };
}

export type FilePreviewTarget = RecentFile & {
  device: DeviceRuntime;
  inspection?: DirectoryListing | { kind: "file"; writable?: boolean };
  parents?: string[];
  anchor?: string | null;
};

/** Opens local file links. The preview panel provides its own navigator for links inside the previewed file. */
export type FilePreviewNavigator = {
  pendingInspection?: AbortController;
  open(target: FilePreviewTarget): void;
  /** The Bot files screen also opens images and downloadable binary files. */
  allSharedFiles?: boolean;
  rememberImage?(file: Pick<FilePreviewTarget, "sessionId" | "path">): void;
};

const key = Symbol("file-preview");

export function provideFilePreviewNavigator(navigator: FilePreviewNavigator) {
  setContext(key, navigator);
}

export function useFilePreview() {
  return getContext<FilePreviewNavigator>(key);
}
