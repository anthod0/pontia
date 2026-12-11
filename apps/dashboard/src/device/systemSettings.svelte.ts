import { ApiError, isAbortError } from "../api/errors";
import type { createApi } from "../api/client";
import { PersistedState, scopedKey } from "$lib/storage";

type SettingsApi = Pick<ReturnType<typeof createApi>, "getSystemSettings" | "patchSystemSettings">;

export class DeviceSystemSettings {
  private readonly saved: PersistedState<"enabled" | "disabled" | "unsupported" | null>;
  private revision = 0;
  private refreshAfterSave = false;
  saving = $state(false);
  failed = $state(false);

  constructor(
    deviceId: string,
    private api: SettingsApi,
  ) {
    this.saved = new PersistedState(scopedKey("pontia.teamSetting", deviceId), null, {
      parse: (value) =>
        value === "enabled" || value === "disabled" || value === "unsupported" ? value : undefined,
      stringify: (value) => value,
    });
  }

  get ready() {
    return this.saved.current !== null;
  }
  get enabled() {
    return this.saved.current !== "disabled";
  }
  get unsupported() {
    return this.saved.current === "unsupported";
  }

  async refresh(signal?: AbortSignal) {
    if (this.saving) {
      this.refreshAfterSave = true;
      return;
    }
    const revision = ++this.revision;
    this.failed = false;
    try {
      const settings = await this.api.getSystemSettings(signal);
      if (!signal?.aborted && revision === this.revision)
        this.saved.current = settings.cowork.enabled ? "enabled" : "disabled";
    } catch (error) {
      if (signal?.aborted || revision !== this.revision || isAbortError(error)) return;
      if (error instanceof ApiError && error.status === 404) this.saved.current = "unsupported";
      else this.failed = true;
    }
  }

  async setEnabled(enabled: boolean) {
    if (this.saving) return;
    this.saving = true;
    this.revision++;
    try {
      const settings = await this.api.patchSystemSettings({ cowork: { enabled } });
      this.saved.current = settings.cowork.enabled ? "enabled" : "disabled";
    } catch (error) {
      if (error instanceof ApiError && error.status === 404) this.saved.current = "unsupported";
      throw error;
    } finally {
      this.saving = false;
      if (this.refreshAfterSave) {
        this.refreshAfterSave = false;
        void this.refresh();
      }
    }
  }
}
