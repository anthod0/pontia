import { createQuery } from "@tanstack/svelte-query";
import type { DeviceRuntime } from "../device/runtime";

export function createSessionCreation(device: DeviceRuntime) {
  function createSessionCreationOptionsQuery() {
    return createQuery(
      () => ({
        queryKey: [device.id, "session-creation-options"],
        queryFn: ({ signal }) => device.api.listSessionCreationOptions({ signal }),
      }),
      () => device.queryClient,
    );
  }
  return { createSessionCreationOptionsQuery };
}
