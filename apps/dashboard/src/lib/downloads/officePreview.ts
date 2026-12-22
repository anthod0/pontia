import { readPreviewBlob } from "./preview";

export async function readOfficePreview(
  response: Response,
  format: "xlsx" | "docx",
  signal: AbortSignal,
) {
  const blob = await readPreviewBlob(response);
  if (!blob) return null;
  signal.throwIfAborted();
  const { default: View, parse } = await import("../../components/chat/OfficePreview.svelte");
  signal.throwIfAborted();
  const document = await parse(await blob.arrayBuffer(), format);
  return { View, document };
}

export type OfficePreview = Awaited<ReturnType<typeof readOfficePreview>>;
