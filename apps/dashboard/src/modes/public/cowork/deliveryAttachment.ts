import { ApiError } from "../../../api/errors";
import type { DeviceRuntime } from "../../../device/runtime";
import type { MessageAttachment } from "../../../features/cowork/types";
import { readStored, writeStored } from "$lib/storage";
import { coworkFetch } from "./client";

const chunkSize = 1 << 20;

async function* uploadChunks(body: ReadableStream<Uint8Array>, skip: number) {
  const reader = body.getReader();
  let buffer = new Uint8Array(chunkSize);
  let used = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      let pos = Math.min(skip, value.length);
      skip -= pos;
      while (pos < value.length) {
        const count = Math.min(chunkSize - used, value.length - pos);
        buffer.set(value.subarray(pos, pos + count), used);
        used += count;
        pos += count;
        if (used === chunkSize) {
          yield buffer.buffer;
          buffer = new Uint8Array(chunkSize);
          used = 0;
        }
      }
    }
    if (used) yield buffer.buffer.slice(0, used);
  } finally {
    reader.releaseLock();
  }
}

export async function deliverAttachment(
  runtime: DeviceRuntime,
  teamId: string,
  file: MessageAttachment,
  storageKey: string,
) {
  let key = readStored(storageKey, { required: true });
  if (!key) {
    key = crypto.randomUUID();
    writeStored(storageKey, key, { required: true });
  }
  const { uploadRequest } = runtime.uploads;
  const query = new URLSearchParams({
    name: file.filename,
    size: String(file.size_bytes),
    sha256: file.sha256,
  });
  let upload = await uploadRequest(`?${query}`, {
    method: "POST",
    headers: { "Idempotency-Key": key },
  });
  if (upload.offset < upload.size) {
    const controller = new AbortController();
    try {
      const { body } = await coworkFetch(`/teams/${teamId}/files/${file.id}`, undefined, {
        signal: runtime.access.apiSignal(controller.signal),
      });
      if (!body) throw new Error("The attachment download has no body.");
      for await (const chunk of uploadChunks(body, upload.offset)) {
        upload = await uploadRequest(`/${upload.upload_id}?offset=${upload.offset}`, {
          method: "PATCH",
          headers: { "Content-Type": "application/octet-stream" },
          body: chunk,
        });
      }
    } finally {
      controller.abort();
    }
  }
  if (!upload.completed) {
    try {
      upload = await uploadRequest(`/${upload.upload_id}/complete`, { method: "POST" });
    } catch (error) {
      if (error instanceof ApiError && error.code === "upload_checksum_mismatch")
        writeStored(storageKey, null, { required: true });
      throw error;
    }
  }
  if (!upload.path) throw new Error("The device returned no path for the attachment.");
  return { path: upload.path, name: file.filename };
}
