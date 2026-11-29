import { translate } from "$lib/i18n";
import type { ApiAccess } from "../../device/apiAccess";
import type { RemoteAccess } from "./remoteAccessLoader.svelte";

type RemoteConnection = ReturnType<RemoteAccess["createRemoteConnection"]>;

export class DeviceOfflineError extends Error {
  constructor() {
    super(translate("devices.offline"));
    this.name = "DeviceOfflineError";
  }
}

export function createApiAccess(
  getConnection: () => RemoteConnection | null,
  entryLifetime: AbortController,
  storageScope: string,
  openLocalhostPreview: ApiAccess["openLocalhostPreview"],
): ApiAccess {
  return {
    openLocalhostPreview,
    apiCredentials: "include",
    apiStreamUnavailableMessage: "Remote device access is not ready.",
    apiUrl: (path) => path,
    async apiFetch(path, init) {
      const connection = getConnection();
      if (!connection) throw new DeviceOfflineError();
      return connection.e2eFetch(path, init);
    },
    apiSignal: (signal) =>
      signal ? AbortSignal.any([entryLifetime.signal, signal]) : entryLifetime.signal,
    applyApiAuthentication(headers) {
      headers.delete("Authorization");
      return true;
    },
    handleApiAuthenticationFailure() {},
    uploadStorageScope: async () => storageScope,
    dispose: () => entryLifetime.abort(),
  };
}
