import { PersistedState } from "$lib/storage";
import type { DashboardHost } from "../../device/hostContext";

export class SidebarLayout {
  private preference = new PersistedState<"multi" | "single">(
    "pontia.sidebarDeviceLayout",
    "single",
    {
      parse: (value) => (value === "multi" ? "multi" : "single"),
      stringify: String,
    },
  );
  readonly collapsedBots = $state<Record<string, string | undefined>>({});
  readonly closedSessions = $state<Record<string, boolean>>({});
  readonly multi = $derived.by(
    () =>
      this.host.mode === "public" &&
      this.host.canSwitchDevice &&
      this.preference.current === "multi",
  );
  private currentHandle = $derived.by(() => this.host.activeDevice?.handle);
  private selectedHandle = $derived(this.multi ? this.currentHandle : undefined);
  constructor(
    private host: Pick<
      DashboardHost,
      "activeDevice" | "devices" | "mode" | "canSwitchDevice" | "selectDevice"
    >,
  ) {
    $effect(() => {
      if (
        this.selectedHandle &&
        !this.host.devices.some((device) => device.handle === this.selectedHandle)
      )
        this.selectedHandle = this.currentHandle;
    });
  }

  select(handle: string | null) {
    this.preference.current = handle === null ? "multi" : "single";
    if (handle !== null && handle !== this.currentHandle) this.host.selectDevice(handle);
  }

  get sessionDevice() {
    return (
      this.host.devices.find((device) => device.handle === this.selectedHandle) ??
      this.host.activeDevice
    );
  }

  selectSessions(handle: string) {
    this.selectedHandle = handle;
  }
}
