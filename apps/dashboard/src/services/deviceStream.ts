import type { DeviceRuntime } from "../device/runtime";
import { isAuthenticationFailure } from "../api/client";
import { readSse } from "./readSse";
import { retryDelay } from "./pageLifecycle";

export function openDeviceStream(
  device: DeviceRuntime,
  path: string,
  onData: (data: string) => void,
  onDisconnect: () => void,
) {
  let controller: AbortController | undefined;
  let retry: ReturnType<typeof setTimeout>;
  let idle: ReturnType<typeof setTimeout>;
  let attempt = 0;

  function stop() {
    controller?.abort();
    clearTimeout(idle);
    clearTimeout(retry);
    attempt = 0;
  }
  async function connect() {
    const headers = new Headers();
    if (!device.access.applyApiAuthentication(headers)) return;
    const current = (controller = new AbortController());
    const signal = device.access.apiSignal(current.signal);
    function reconnect() {
      if (signal.aborted) return;
      clearTimeout(idle);
      current.abort();
      retry = setTimeout(connect, retryDelay(attempt++));
      onDisconnect();
    }
    function activity() {
      if (signal.aborted) return;
      clearTimeout(idle);
      idle = setTimeout(reconnect, 45000);
    }
    idle = setTimeout(reconnect, 8000);
    try {
      const response = await device.access.apiFetch(device.access.apiUrl(path), {
        headers,
        credentials: device.access.apiCredentials,
        signal,
      });
      if (signal.aborted) return;
      clearTimeout(idle);
      if (isAuthenticationFailure(response.status)) {
        device.access.handleApiAuthenticationFailure();
        return;
      }
      if (response.status === 404) return;
      if (response.ok && response.body) {
        attempt = 0;
        activity();
        await readSse(
          response.body,
          (data) => {
            if (!signal.aborted) onData(data);
          },
          activity,
        );
      }
    } catch {
      // A replacement subscription receives a fresh snapshot.
    }
    reconnect();
  }
  const unsubscribe = device.connection.openEpoch.subscribe((epoch) => {
    stop();
    if (epoch !== null) void connect();
  });
  return () => {
    unsubscribe();
    stop();
  };
}
