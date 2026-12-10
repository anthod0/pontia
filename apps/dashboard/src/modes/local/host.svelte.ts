import { fromStore } from "svelte/store";
import { translate } from "$lib/i18n";
import { navigate } from "$lib/navigation";
import type { DashboardHost, HostDevice } from "../../device/hostContext";
import type { DeviceRuntime } from "../../device/runtime";

export function createLocalHost(getRuntime: () => DeviceRuntime): DashboardHost {
  const runtime = $derived(getRuntime());
  const status = $derived(fromStore(runtime.connection.sseStatus));
  let retryState = $state<HostDevice["retryState"]>();
  let stopRetryTracking: (() => void) | undefined;
  const device: HostDevice = {
    get id() {
      return runtime.id;
    },
    get handle() {
      return runtime.id;
    },
    get name() {
      return runtime.name ?? translate("downloads.localDevice");
    },
    get state() {
      if (status.current === "open") return "online";
      if (status.current === "closed" || status.current === "error") return "offline";
      return "connecting";
    },
    get retryState() {
      return retryState;
    },
    get runtime() {
      return runtime;
    },
  };
  function reconnect() {
    stopRetryTracking?.();
    runtime.events.stopEventStream();
    retryState = "retrying";
    runtime.events.startEventStream();
    stopRetryTracking = runtime.connection.sseStatus.subscribe((current) => {
      if (current === "closed" || current === "error") retryState = "failed";
      if (current !== "open") return;
      retryState = undefined;
      queueMicrotask(() => {
        stopRetryTracking?.();
        stopRetryTracking = undefined;
      });
    });
  }
  return {
    mode: "local",
    devices: [device],
    activeDevice: device,
    previousDevice: null,
    canSwitchDevice: false,
    routeScope: undefined,
    listConfirmed: true,
    signInUrl: undefined,
    loadError: null,
    onboarding: false,
    hasActiveCliSession: false,
    loadingDevices: false,
    checkingDevices: false,
    selectDevice() {},
    retryActiveOrRefresh: reconnect,
    retryDevice: reconnect,
    async checkDevices() {
      reconnect();
      return true;
    },
    openNewChat: () => void navigate("/chat"),
    openSettings: () => void navigate("/settings/common"),
  };
}
