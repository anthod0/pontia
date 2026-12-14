import { ApiError } from "./errors";

import type { DeviceRuntime } from "../device/runtime";

export type DirectoryListing = {
  kind: "directory";
  entries: { name: string; path: string; kind: "file" | "directory" }[];
  truncated: boolean;
};
export type PathInspection =
  | DirectoryListing
  | { kind: "file"; media_type: string; binary: boolean };

export interface FileInfo {
  size: number;
  media_type: string;
  etag: string | null;
}

export function createFileApi(device: DeviceRuntime) {
  async function fileRequest(
    sessionId: string,
    path: string,
    method: "GET" | "HEAD",
    signal?: AbortSignal,
    endpoint: "content" | "inspect" | "markdown-image" = "content",
    document?: string,
  ): Promise<Response> {
    const headers = new Headers();
    device.access.applyApiAuthentication(headers);
    const query = new URLSearchParams({ path });
    if (document !== undefined) query.set("document", document);
    const response = await device.access.apiFetch(
      device.access.apiUrl(
        `/api/v1/sessions/${encodeURIComponent(sessionId)}/files/${endpoint}?${query}`,
      ),
      {
        method,
        headers,
        credentials: device.access.apiCredentials,
        signal: device.access.apiSignal(signal),
      },
    );
    if (!response.ok) {
      if (response.status === 401) device.access.handleApiAuthenticationFailure();
      // A HEAD response has no error body.
      const body = method === "GET" ? await response.json().catch(() => null) : null;
      throw new ApiError(
        body?.error?.message ?? response.statusText,
        body?.error?.code ?? (response.status === 404 ? "not_found" : "request_failed"),
        response.status,
      );
    }
    return response;
  }

  function pathFileContent(sessionId: string, path: string, signal?: AbortSignal) {
    return fileRequest(sessionId, path, "GET", signal);
  }

  /** Size and detected type of a local file, without reading its content. */
  async function pathFileInfo(
    sessionId: string,
    path: string,
    signal?: AbortSignal,
  ): Promise<FileInfo> {
    const response = await fileRequest(sessionId, path, "HEAD", signal);
    return {
      size: Number(response.headers.get("Content-Length") ?? 0),
      media_type: response.headers.get("Content-Type")?.split(";")[0] ?? "",
      etag: response.headers.get("ETag"),
    };
  }

  function markdownImage(sessionId: string, document: string, path: string, signal: AbortSignal) {
    return fileRequest(sessionId, path, "GET", signal, "markdown-image", document);
  }

  async function inspectPath(
    sessionId: string,
    path: string,
    signal?: AbortSignal,
  ): Promise<PathInspection> {
    const response = await fileRequest(sessionId, path, "GET", signal, "inspect");
    return response.json();
  }

  return { inspectPath, pathFileContent, pathFileInfo, markdownImage };
}
