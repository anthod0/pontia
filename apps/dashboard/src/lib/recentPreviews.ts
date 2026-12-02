import type { LocalhostPreviewTarget } from "./localhostPreview";
import { PersistedState, scopedKey } from "./storage";

const recentPreviewLimit = 10;

/** Puts `preview` first. An address already listed moves up instead of appearing twice. */
export function withRecentPreview(
  previews: LocalhostPreviewTarget[],
  preview: LocalhostPreviewTarget,
): LocalhostPreviewTarget[] {
  return [preview, ...previews.filter((entry) => entry.rawHref !== preview.rawHref)].slice(
    0,
    recentPreviewLimit,
  );
}

// Localhost pages opened in preview tabs survive reloads, per device.
export function createRecentPreviews(deviceId: string): PersistedState<LocalhostPreviewTarget[]> {
  return new PersistedState<LocalhostPreviewTarget[]>(
    scopedKey("pontia.recentPreviews", deviceId),
    [],
    {
      parse: (saved) => JSON.parse(saved) as LocalhostPreviewTarget[],
      stringify: (previews) => (previews.length ? JSON.stringify(previews) : null),
    },
  );
}
