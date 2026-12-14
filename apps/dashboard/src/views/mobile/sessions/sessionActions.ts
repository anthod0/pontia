import { toast } from "svelte-sonner";
import { translate } from "$lib/i18n";
import { isAbortError } from "../../../api/errors";
import type { SessionView } from "../../../api/types";
import type { SessionListController } from "../../../features/sessions/sessionList.svelte";

export async function run(action: () => Promise<unknown>) {
  try {
    await action();
  } catch (e) {
    if (!isAbortError(e))
      toast.error(e instanceof Error ? e.message : String(e), { duration: 6000 });
  }
}

export function toggleSession(
  sessions: Pick<SessionListController, "pin" | "archive">,
  session: SessionView,
  action: "pin" | "archive",
) {
  const pinned = !!session.pinned_at;
  const archived = !!session.archived_at;
  const message =
    action === "pin"
      ? pinned
        ? "sessions.unpinnedToast"
        : "sessions.pinnedToast"
      : archived
        ? "sessions.unarchivedToast"
        : "sessions.archivedToast";
  return run(async () => {
    await sessions[action](session);
    toast.success(translate(message), {
      id: `session-action-${session.session_id}`,
      action: {
        label: translate("common.undo"),
        onClick: () =>
          void run(async () => {
            if (action === "archive") await sessions.archive(session, archived);
            // Archiving also clears the pin.
            if (action === "pin" || (!archived && pinned)) await sessions.pin(session, pinned);
          }),
      },
    });
  });
}
