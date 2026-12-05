import { CoworkApi, filePath } from "../../../features/cowork/api";
import { PREVIEW_TYPES } from "$lib/downloads/preview";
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

export async function coworkFetch(
  path: string,
  body?: object,
  options?: CoworkOptions,
): Promise<Response> {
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
  if (!response.ok) {
    const body = await response.json().catch(() => null);
    throw new CoworkError(
      response.status,
      typeof body?.error === "string"
        ? body.error
        : response.statusText || `HTTP ${response.status}`,
    );
  }
  return response;
}

export async function cowork<T>(path: string, body?: object, options?: CoworkOptions): Promise<T> {
  const response = await coworkFetch(path, body, options);
  return response.status === 204 ? (undefined as T) : response.json();
}

const api = new CoworkApi(cowork);

export function readFile(teamId: string, fileId: string, signal: AbortSignal) {
  return coworkFetch(filePath(teamId, fileId), undefined, { signal });
}

export async function coworkUpload(
  teamId: string,
  channelId: string,
  file: File,
  signal: AbortSignal,
  reserved: (id: string) => void,
  progress: (percent: number) => void,
) {
  const digest = await crypto.subtle.digest("SHA-256", await file.arrayBuffer());
  signal.throwIfAborted();
  const sha256 = Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join(
    "",
  );
  const bitmap = PREVIEW_TYPES.has(file.type)
    ? await createImageBitmap(file).catch(() => null)
    : null;
  const dimensions = bitmap && { width: bitmap.width, height: bitmap.height };
  bitmap?.close();
  signal.throwIfAborted();
  // Finish the reservation even after cancellation so the caller can release its file ID.
  const grant = await api.reserveFile(teamId, channelId, {
    filename: file.name,
    content_type: file.type || "application/octet-stream",
    size_bytes: file.size,
    sha256,
    ...dimensions,
  });
  reserved(grant.file_id);
  signal.throwIfAborted();
  if (grant.upload_url) {
    const url = "https://pontia.dev" + grant.upload_url;
    await new Promise<void>((resolve, reject) => {
      const xhr = new XMLHttpRequest();
      const abort = () => xhr.abort();
      xhr.open("PUT", url);
      xhr.setRequestHeader("Content-Type", "application/octet-stream");
      xhr.upload.onprogress = (event) => {
        if (event.lengthComputable)
          progress(Math.min(99, Math.floor((100 * event.loaded) / event.total)));
      };
      xhr.onload = () =>
        xhr.status >= 200 && xhr.status < 300
          ? resolve()
          : reject(new Error("Upload failed (" + xhr.status + ")"));
      xhr.onerror = () => reject(new Error("Upload failed"));
      xhr.onabort = () => reject(signal.reason);
      xhr.onloadend = () => signal.removeEventListener("abort", abort);
      signal.addEventListener("abort", abort);
      xhr.send(file);
    });
  }
  progress(100);
}

export async function downloadFile(teamId: string, fileId: string) {
  const { download_url } = await api.downloadTicket(teamId, fileId);
  const link = document.createElement("a");
  link.href = "https://pontia.dev" + download_url;
  link.download = "";
  link.referrerPolicy = "no-referrer";
  link.click();
}
