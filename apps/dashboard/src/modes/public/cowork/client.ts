import type { CoworkOptions } from "../../../features/cowork/types";
import { loadRemoteAccess } from "../remoteAccessLoader.svelte";

import { CoworkError } from "../../../features/cowork/context";

let refresh: Promise<unknown> | undefined;
let generation = 0;

export function refreshCoworkSession() {
  return (refresh ??= loadRemoteAccess()
    .then((remote) => remote.getCloudProfile())
    .then(() => {
      generation++;
    })
    .finally(() => {
      refresh = undefined;
    }));
}

export async function cowork<T>(path: string, body?: object, options?: CoworkOptions): Promise<T> {
  const initial = generation;
  const send = () =>
    // oxlint-disable-next-line no-restricted-globals -- Cowork is a Cloud API.
    fetch("https://pontia.dev/api/cowork" + path, {
      credentials: "include",
      method: options?.method ?? (body ? "POST" : "GET"),
      signal: options?.signal,
      ...(body && {
        headers: {
          "Content-Type": body instanceof Blob ? "application/octet-stream" : "application/json",
        },
        body: body instanceof Blob ? body : JSON.stringify(body),
      }),
    });
  let response = await send();
  if (response.status === 401) {
    if (initial === generation) await refreshCoworkSession();
    response = await send();
  }
  if (!response.ok) throw new CoworkError(response.status, (await response.json()).error);
  return response.status === 204 ? (undefined as T) : response.json();
}
