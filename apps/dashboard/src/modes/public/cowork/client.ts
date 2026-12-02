import { loadRemoteAccess } from "../remoteAccessLoader.svelte";

import { CoworkError } from "../../../features/cowork/context";

let refresh: Promise<unknown> | undefined;
let generation = 0;

export async function cowork<T>(path: string, body?: object): Promise<T> {
  const initial = generation;
  const send = () =>
    // oxlint-disable-next-line no-restricted-globals -- Cowork is a Cloud API.
    fetch("https://pontia.dev/api/cowork" + path, {
      credentials: "include",
      ...(body && {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      }),
    });
  let response = await send();
  if (response.status === 401) {
    if (initial === generation) {
      refresh ??= loadRemoteAccess()
        .then((remote) => remote.getCloudProfile())
        .then(() => {
          generation++;
        })
        .finally(() => {
          refresh = undefined;
        });
      await refresh;
    }
    response = await send();
  }
  if (!response.ok) throw new CoworkError(response.status, (await response.json()).error);
  return response.json();
}
