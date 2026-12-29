import type { DirectoryListing } from "../../api/sessionFiles";
import { getContext, setContext } from "svelte";
import type { DeviceRuntime } from "../../device/runtime";

export type FilePreviewTarget = {
  device: DeviceRuntime;
  sessionId: string;
  path: string;
  inspection?: DirectoryListing | { kind: "file"; writable?: boolean };
  parents?: string[];
  revealPath?: string;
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
