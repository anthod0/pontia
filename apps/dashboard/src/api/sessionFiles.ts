import { ApiError } from "./errors";

import type { DeviceRuntime } from "../device/runtime";

export type DirectoryListing = {
  kind: "directory";
  entries: { name: string; path: string; kind: "file" | "directory" }[];
  truncated: boolean;
};
export type PathInspection =
  | DirectoryListing
  | { kind: "file"; media_type: string; binary: boolean; writable: boolean };

export interface FileInfo {
  size: number;
  media_type: string;
  etag: string | null;
}

export async function saveSessionFileContent(
  device: DeviceRuntime,
  sessionId: string,
  path: string,
  input: { text: string; expectedVersion: string },
): Promise<{ version: string }> {
  const response = await fileRequest(device, sessionId, path, "PUT", {
    body: JSON.stringify(input),
  });
  return response.json();
}

async function fileRequest(
  device: DeviceRuntime,
  sessionId: string,
  path: string,
  method: "GET" | "HEAD" | "PUT",
  {
    signal,
    endpoint = "content",
    document,
    body,
  }: {
    signal?: AbortSignal;
    endpoint?: "content" | "inspect" | "markdown-image";
    document?: string;
    body?: string;
  },
): Promise<Response> {
  const headers = new Headers();
  if (body) headers.set("Content-Type", "application/json");
  device.access.applyApiAuthentication(headers);
  const query = new URLSearchParams({ path });
  if (document !== undefined) query.set("document", document);
  const response = await device.access.apiFetch(
    device.access.apiUrl(
      `/api/v1/sessions/${encodeURIComponent(sessionId)}/files/${endpoint}?${query}`,
    ),
    {
      method,
      body,
      headers,
      credentials: device.access.apiCredentials,
      signal: device.access.apiSignal(signal),
    },
  );
  if (!response.ok) {
    if (response.status === 401) device.access.handleApiAuthenticationFailure();
    // A HEAD response has no error body.
    const error = method !== "HEAD" ? await response.json().catch(() => null) : null;
    throw new ApiError(
      error?.error?.message ?? response.statusText,
      error?.error?.code ?? (response.status === 404 ? "not_found" : "request_failed"),
      response.status,
    );
  }
  return response;
}

export function createFileApi(device: DeviceRuntime) {
  function pathFileContent(sessionId: string, path: string, signal?: AbortSignal) {
    return fileRequest(device, sessionId, path, "GET", { signal });
  }

  /** Size and detected type of a local file, without reading its content. */
  async function pathFileInfo(
    sessionId: string,
    path: string,
    signal?: AbortSignal,
  ): Promise<FileInfo> {
    const response = await fileRequest(device, sessionId, path, "HEAD", { signal });
    return {
      size: Number(response.headers.get("Content-Length") ?? 0),
      media_type: response.headers.get("Content-Type")?.split(";")[0] ?? "",
      etag: response.headers.get("ETag"),
    };
  }

  function markdownImage(sessionId: string, document: string, path: string, signal: AbortSignal) {
    return fileRequest(device, sessionId, path, "GET", {
      signal,
      endpoint: "markdown-image",
      document,
    });
  }

  async function inspectPath(
    sessionId: string,
    path: string,
    signal?: AbortSignal,
  ): Promise<PathInspection> {
    const response = await fileRequest(device, sessionId, path, "GET", {
      signal,
      endpoint: "inspect",
    });
    return response.json();
  }

  return { inspectPath, pathFileContent, pathFileInfo, markdownImage };
}
