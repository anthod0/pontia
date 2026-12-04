import { fail } from "../types";
import type { FileRow } from "../do/files";

const raster = new Set(["image/png", "image/jpeg", "image/gif", "image/webp"]);

function imageHeader(bytes: Uint8Array, file: FileRow) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (i: number, n: number) => String.fromCharCode(...bytes.subarray(i, i + n));
  let type = "",
    width = 0,
    height = 0;
  if (bytes.length >= 24 && tag(0, 8) === "\x89PNG\r\n\x1a\n" && tag(12, 4) === "IHDR") {
    type = "image/png";
    width = view.getUint32(16);
    height = view.getUint32(20);
  } else if (bytes.length >= 10 && ["GIF87a", "GIF89a"].includes(tag(0, 6))) {
    type = "image/gif";
    width = view.getUint16(6, true);
    height = view.getUint16(8, true);
  } else if (bytes.length >= 20 && tag(0, 4) === "RIFF" && tag(8, 4) === "WEBP") {
    type = "image/webp";
    if (tag(12, 4) === "VP8X" && bytes.length >= 30) {
      width = 1 + bytes[24] + (bytes[25] << 8) + (bytes[26] << 16);
      height = 1 + bytes[27] + (bytes[28] << 8) + (bytes[29] << 16);
    } else if (tag(12, 4) === "VP8L" && bytes.length >= 25 && bytes[20] === 47) {
      const bits = view.getUint32(21, true);
      width = 1 + (bits & 16383);
      height = 1 + ((bits >>> 14) & 16383);
    } else if (tag(12, 4) === "VP8 " && bytes.length >= 30 && tag(23, 3) === "\x9d\x01\x2a") {
      width = view.getUint16(26, true) & 16383;
      height = view.getUint16(28, true) & 16383;
    }
  } else if (tag(0, 3) === "\xff\xd8\xff") {
    type = "image/jpeg";
    for (let i = 2; i + 9 <= bytes.length && bytes[i] === 255;) {
      const marker = bytes[i + 1],
        length = view.getUint16(i + 2);
      if (marker === 255) {
        i++;
        continue;
      }
      if (length < 2 || marker === 218) break;
      if (marker >= 192 && marker <= 207 && ![196, 200, 204].includes(marker)) {
        height = view.getUint16(i + 5);
        width = view.getUint16(i + 7);
        break;
      }
      i += length + 2;
    }
  }
  if (raster.has(file.content_type) && type !== file.content_type) fail("unsupported_image");
  return {
    content_type: type || file.content_type,
    width: width || (type ? file.width : null),
    height: height || (type ? file.height : null),
  };
}

export async function putVerified(bucket: R2Bucket, f: FileRow, body: ReadableStream<Uint8Array>) {
  const expected = f.r2_key.slice(-64);
  const header = new Uint8Array(Math.min(65536, f.size_bytes));
  const digest = new (crypto as Crypto & { DigestStream: typeof DigestStream }).DigestStream(
    "SHA-256",
  );
  const hash = digest.getWriter();

  let size = 0;
  let last: Uint8Array | undefined;
  let info: ReturnType<typeof imageHeader>;
  const verified = body.pipeThrough(
    new TransformStream<Uint8Array, Uint8Array>({
      async transform(chunk, controller) {
        if (size + chunk.length > f.size_bytes) fail("file_too_large");
        if (size < header.length) header.set(chunk.subarray(0, header.length - size), size);
        size += chunk.length;
        await hash.write(chunk);
        if (size === f.size_bytes && chunk.length) {
          last = chunk;
          return;
        }
        controller.enqueue(chunk);
      },
      async flush(controller) {
        if (size !== f.size_bytes) fail("invalid_input");
        await hash.close();
        if (new Uint8Array(await digest.digest).toHex() !== expected) fail("hash_mismatch");
        info = imageHeader(header, f);
        if (last) controller.enqueue(last);
      },
    }),
  );
  if (f.size_bytes === 0) {
    await verified.pipeTo(new WritableStream());
    await bucket.put(f.r2_key, new Uint8Array(), { sha256: expected });
    return info!;
  }
  const stream = new FixedLengthStream(f.size_bytes);
  const abort = new AbortController();
  const [pump, put] = await Promise.allSettled([
    verified.pipeTo(stream.writable, { signal: abort.signal }),
    bucket.put(f.r2_key, stream.readable, { sha256: expected }).catch((error) => {
      abort.abort(error);
      throw error;
    }),
  ]);
  if (pump.status === "rejected") throw pump.reason;
  if (put.status === "rejected") throw put.reason;
  return info!;
}

export async function download(bucket: R2Bucket, f: FileRow, ifNoneMatch?: string) {
  const etag = '"' + f.r2_key.slice(-64) + '"';
  const encoded = encodeURIComponent(f.filename).replace(
    /['()*]/g,
    (c) => "%" + c.charCodeAt(0).toString(16),
  );
  const fallback = f.filename.replace(/[^a-zA-Z0-9 ._-]/g, "_");
  const headers = new Headers({
    "Content-Disposition": `attachment; filename="${fallback}"; filename*=UTF-8''${encoded}`,
    "Content-Type": raster.has(f.content_type) ? f.content_type : "application/octet-stream",
    "X-Content-Type-Options": "nosniff",
    "Content-Security-Policy": "default-src 'none'; style-src 'none'; script-src 'none'; sandbox",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "no-referrer",
    "Cross-Origin-Resource-Policy": "same-site",
    "Cache-Control": "private, no-cache",
    ETag: etag,
  });
  if (ifNoneMatch === etag) return new Response(null, { headers, status: 304 });
  const obj = (await bucket.get(f.r2_key)) ?? fail("not_found");
  headers.set("Content-Length", String(obj.size));
  return new Response(obj.body, { headers });
}
