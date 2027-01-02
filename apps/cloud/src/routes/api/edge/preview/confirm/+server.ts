import { confirmEdgePreview } from "$lib/server/edge-preview";
import type { RequestHandler } from "./$types";

export const POST: RequestHandler = confirmEdgePreview;
