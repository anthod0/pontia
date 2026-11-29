export interface Lane {
  id: number;
  color: number;
}
export interface Slot extends Lane {
  sha: string;
}
export interface Edge extends Lane {
  kind: "top" | "bottom" | "v" | "in" | "out";
  from: number;
  to: number;
}
export interface GraphRow extends Lane {
  column: number;
  edges: Edge[];
  after: (Slot | null)[];
  merged: Lane[];
  width: number;
}

export function layoutGraph(commits: { sha: string; parents: string[] }[]): GraphRow[] {
  let slots: (Slot | null)[] = [];
  let nextId = 1;
  let nextColor = 0;

  function branch(column: number, after: (Slot | null)[]): Lane {
    const distances = Array<number>(6).fill(Infinity);
    for (const lanes of [slots, after]) {
      lanes.forEach((lane, index) => {
        if (lane && lane.color >= 0)
          distances[lane.color] = Math.min(distances[lane.color], Math.abs(index - column));
      });
    }
    const farthest = Math.max(...distances);
    while (distances[nextColor] !== farthest) nextColor = (nextColor + 1) % distances.length;
    const color = nextColor;
    nextColor = (color + 1) % distances.length;
    return { id: nextId++, color };
  }

  const freeColumn = (lanes: (Slot | null)[]) => {
    const empty = lanes.indexOf(null);
    return empty === -1 ? lanes.length : empty;
  };
  return commits.map(({ sha, parents }, index) => {
    const waiting = slots.findIndex((lane) => lane?.sha === sha);
    const column = waiting < 0 ? freeColumn(slots) : waiting;
    const lane = slots[column] ?? (index === 0 ? { id: 0, color: -1 } : branch(column, []));
    const edges: Edge[] = [];
    const after = slots.map((slot, from) => {
      if (!slot) return null;
      const ends = slot.sha === sha;
      edges.push({
        ...slot,
        kind: ends ? (from === column ? "top" : "in") : "v",
        from,
        to: ends ? column : from,
      });
      return ends ? null : slot;
    });
    if (parents.length) {
      after[column] = { ...lane, sha: parents[0] };
      edges.push({ ...lane, kind: "bottom", from: column, to: column });
    }
    const merged = parents.slice(1).map((parent) => {
      let to = after.findIndex((slot) => slot?.sha === parent);
      if (to < 0) {
        to = freeColumn(after);
        after[to] = { ...branch(to, after), sha: parent };
      }
      const target = after[to]!;
      edges.push({ ...target, kind: "out", from: column, to });
      return target;
    });
    const width = Math.max(column + 1, slots.length, after.length);
    while (after.length && !after.at(-1)) after.pop();
    slots = after;
    return { id: lane.id, color: lane.color, column, edges, after, merged, width };
  });
}

export function focusLanes(row?: GraphRow) {
  return new Set(
    row ? [row.id, ...row.merged.map((lane) => lane.id)].filter((id) => id !== 0) : [],
  );
}

export function laneColor(color: number) {
  return color < 0 ? "var(--git-lane-main)" : `var(--git-lane-${color})`;
}

export function graphGeometry(columns: number, narrow: boolean) {
  const pitch = narrow ? 11 : columns <= 6 ? 14 : Math.max(10, Math.floor(70 / (columns - 1)));
  const cap = narrow ? 4 : 1 + Math.floor(70 / pitch);
  return {
    pitch,
    cap,
    radius: narrow ? 5 : 6,
    width: !narrow && columns > 6 ? 86 : 16 + (Math.min(Math.max(columns, 1), cap) - 1) * pitch,
    x: (column: number) => 8 + Math.min(column, cap - 1) * pitch,
  };
}
export type Geometry = ReturnType<typeof graphGeometry>;
