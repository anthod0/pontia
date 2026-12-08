import type { SessionView, WorkspaceView } from "../../api/types";
import { avatarColors, colorOptions } from "../bots/avatar";

function markColor(id: string) {
  let hash = 0;
  for (const char of id) hash = (Math.imul(hash, 31) + char.codePointAt(0)!) >>> 0;
  return avatarColors[colorOptions[hash % colorOptions.length]];
}

export function workspaceGroups(active: SessionView[], workspaces: WorkspaceView[], other: string) {
  const grouped = new Map<string, SessionView[]>();
  for (const session of active) {
    const id = session.workspace_id ?? "";
    if (!grouped.has(id)) grouped.set(id, []);
    grouped.get(id)!.push(session);
  }
  const groups = Array.from(grouped, ([id, sessions]) => {
    const workspace = workspaces.find((w) => w.workspace_id === id);
    const path = workspace?.display_path || sessions[0].workspace || "";
    const name = id ? workspace?.name || path.split(/[/\\]/).filter(Boolean).at(-1) || id : other;
    sessions.sort(
      (a, b) =>
        Number(!!b.pinned_at) - Number(!!a.pinned_at) || b.updated_at.localeCompare(a.updated_at),
    );
    const attention = sessions.find((s) =>
      ["interrupted", "waiting_for_interaction"].includes(s.state),
    );
    const running = sessions.find((s) => ["busy", "starting"].includes(s.state));
    return {
      id,
      path,
      name,
      sessions,
      state: attention?.state ?? running?.state,
      used: workspace?.last_used_at ?? "",
      mark: id ? Array.from(name)[0].toUpperCase() : "·",
      color: id ? markColor(id) : undefined,
    };
  });
  const initials = groups.map((g) => g.mark);
  for (const group of groups) {
    if (!group.id || initials.indexOf(group.mark) === initials.lastIndexOf(group.mark)) continue;
    const words = group.name
      .replace(/([a-z])([A-Z])/g, "$1 $2")
      .split(/[-_.\s]+/)
      .filter(Boolean);
    group.mark = (
      words.length > 1
        ? words.slice(0, 2).map((w) => Array.from(w)[0])
        : Array.from(group.name).slice(0, 2)
    )
      .join("")
      .toUpperCase();
  }
  return groups.sort((a, b) => b.used.localeCompare(a.used) || a.id.localeCompare(b.id));
}
export type WorkspaceGroup = ReturnType<typeof workspaceGroups>[number];
