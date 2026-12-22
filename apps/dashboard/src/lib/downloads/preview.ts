import { responseSize } from "./save";
import { rasterTypes, isImagePath } from "./localFilePath";
import type { FileInfo } from "../../api/sessionFiles";
import type { DeviceRuntime } from "../../device/runtime";

export const IMAGE_PREVIEW_LIMIT = 25 * 1024 * 1024;

export const PREVIEW_TYPES = new Set([...Object.values(rasterTypes), "image/vnd.microsoft.icon"]);

export function canPreviewImage(file: Pick<FileInfo, "size" | "media_type">): boolean {
  return file.size <= IMAGE_PREVIEW_LIMIT && PREVIEW_TYPES.has(file.media_type);
}

export function isRasterPreview(path: string, mediaType: string): boolean {
  return PREVIEW_TYPES.has(mediaType) || isImagePath(path);
}

interface Preview {
  key: string;
  version?: string;
  url: Promise<string | null>;
  refs: number;
}

export function createPreviews(device: DeviceRuntime) {
  const previews = new Map<string, Preview>();
  // A replaced version can still be displayed by another view.
  const owners = new Map<string, Preview>();

  /** Each non-null result must be released when its view stops using it. */
  async function imageUrl(
    sessionId: string,
    path: string,
    version?: string,
  ): Promise<string | null> {
    const scope = await device.access.uploadStorageScope();
    const key = JSON.stringify([scope, path]);
    const current = previews.get(key);
    if (current && (!version || !current.version || version === current.version)) {
      current.version ??= version;
      current.refs++;
      return current.url;
    }

    const preview: Preview = {
      key,
      version,
      refs: 1,
      url: device.fileApi
        .pathFileContent(sessionId, path)
        .then(readPreview)
        .then((blob) => {
          if (!blob) return null;
          const url = URL.createObjectURL(blob);
          owners.set(url, preview);
          return url;
        }),
    };
    previews.set(key, preview);
    try {
      const url = await preview.url;
      if (!url && previews.get(key) === preview) previews.delete(key);
      return url;
    } catch (error) {
      if (previews.get(key) === preview) previews.delete(key);
      throw error;
    }
  }

  function release(url: string | null | undefined) {
    if (!url) return;
    const preview = owners.get(url);
    if (!preview || --preview.refs > 0) return;
    owners.delete(url);
    if (previews.get(preview.key) === preview) previews.delete(preview.key);
    URL.revokeObjectURL(url);
  }

  /** Reads a local image by path. Not cached because the file can change on disk. */
  async function pathImagePreview(
    sessionId: string,
    path: string,
    signal?: AbortSignal,
  ): Promise<Blob | null> {
    return readPreview(await device.fileApi.pathFileContent(sessionId, path, signal));
  }

  return { imageUrl, release, pathImagePreview };
}

const mediaTypes = new Map(
  Object.entries({
    mp4: "video/mp4",
    m4v: "video/mp4",
    webm: "video/webm",
    mov: "video/quicktime",
    mp3: "audio/mpeg",
    wav: "audio/wav",
    m4a: "audio/mp4",
    flac: "audio/flac",
    ogg: "audio/ogg",
    aac: "audio/aac",
  }),
);

export function mediaType(path: string) {
  const extension = /\.([^./]+)$/.exec(path)?.[1];
  return extension && mediaTypes.get(extension.toLowerCase());
}

export async function readPreview(response: Response): Promise<Blob | null> {
  const type = response.headers.get("Content-Type")?.split(";")[0] ?? "";
  if (!PREVIEW_TYPES.has(type)) {
    await response.body?.cancel();
    return null;
  }
  return readPreviewBlob(response, type);
}

export async function readPreviewBlob(response: Response, type = ""): Promise<Blob | null> {
  if ((responseSize(response) ?? 0) > IMAGE_PREVIEW_LIMIT) {
    await response.body?.cancel();
    return null;
  }
  if (!response.body) return new Blob([], { type });
  const reader = response.body.getReader();
  let received = 0;
  const chunks: ArrayBuffer[] = [];
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) return new Blob(chunks, { type });
      received += value.byteLength;
      if (received > IMAGE_PREVIEW_LIMIT) return null;
      chunks.push(value.slice().buffer);
    }
  } finally {
    await reader.cancel();
    reader.releaseLock();
  }
}
