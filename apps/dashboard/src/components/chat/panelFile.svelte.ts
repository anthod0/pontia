import type { DeviceRuntime } from "../../device/runtime";
import type { FilePreviewTarget } from "./filePreviewContext";

/** External selections start a new preview history. Following links updates the visible file within it. */
export class PanelFile {
  beforeClose = $state.raw<() => boolean>();
  entry = $state.raw<FilePreviewTarget | null>(null);
  current = $derived(this.entry);

  restore(device: DeviceRuntime, path: string | null, sessionId: string | null) {
    if (this.current?.path === path && this.current?.sessionId === sessionId) return;
    this.entry = path && sessionId ? { device, path, sessionId } : null;
  }
}
