import type { Edge, Geometry, GraphRow, Lane, Slot } from "./gitGraph";

interface Stroke {
  d: string;
  color: number;
  role: "rail" | "bus" | "fold" | "gap";
  active: boolean;
}

export function straightRails(slots: (Slot | null)[], g: Geometry, focus: Set<number>) {
  const columns = new Map<number, Lane[]>();
  slots.forEach((lane, i) => {
    if (!lane) return;
    const x = g.x(i);
    const lanes = columns.get(x) ?? [];
    lanes.push(lane);
    columns.set(x, lanes);
  });
  return Array.from(columns, ([x, lanes]) => {
    const active = lanes.find((lane) => focus.has(lane.id));
    return {
      x,
      color: (active ?? lanes[0]).color,
      active: !!active,
      folded: !active && lanes.length > 1,
    };
  });
}

export function drawRow(row: GraphRow, g: Geometry, height: number, focus: Set<number>) {
  const cy = height / 2;
  const x = g.x(row.column);
  const connections = row.edges.filter((e) => g.x(e.from) !== g.x(e.to));
  const offset =
    connections.some((e) => e.kind === "in") && connections.some((e) => e.kind === "out")
      ? 2.75
      : 0;
  const base: Stroke[] = [];
  const overlay: Stroke[] = [];
  const stroke = (
    d: string,
    lane: Lane,
    role: Stroke["role"] = "rail",
    active = focus.has(lane.id),
  ) => {
    (active ? overlay : base).push({ d, color: lane.color, role, active });
  };

  // Resolve each half independently. A folded through-rail can coincide with
  // both an arriving lane and a different departing lane in the same row.
  const stems = { in: new Set<number>(), out: new Set<number>() };
  for (const top of [true, false]) {
    const halves = new Map<number, Lane[]>();
    for (const e of row.edges) {
      if (g.x(e.from) !== g.x(e.to)) continue;
      if (e.kind !== "v" && top !== (e.kind === "top" || e.kind === "in")) continue;
      const position = g.x(e.from);
      const lanes = halves.get(position) ?? [];
      lanes.push(e);
      halves.set(position, lanes);
    }
    for (const [position, lanes] of halves) {
      const active = lanes.find((lane) => focus.has(lane.id));
      const folded =
        new Set(lanes.map((lane) => lane.id)).size > 1 ||
        (position === g.x(g.cap - 1) &&
          connections.some((e) =>
            top
              ? e.kind === "in" && g.x(e.from) === position
              : e.kind === "out" && g.x(e.to) === position,
          ));
      stems[top ? "in" : "out"].add(position);
      stroke(
        `M${position} ${top ? 0 : cy}V${top ? cy : height}`,
        active ?? lanes[0],
        folded && !active ? "fold" : "rail",
      );
    }
  }

  const groups = new Map<string, Edge[]>();
  for (const edge of connections) {
    const key = edge.kind + Math.sign(edge.to - edge.from);
    const group = groups.get(key) ?? [];
    group.push(edge);
    groups.set(key, group);
  }

  for (const group of groups.values()) {
    const incoming = group[0].kind === "in";
    const y = cy + (incoming ? -offset : offset);
    const branchX = (edge: Edge) => g.x(incoming ? edge.from : edge.to);
    const direction = Math.sign(branchX(group[0]) - x);
    const far = direction > 0 ? Math.max(...group.map(branchX)) : Math.min(...group.map(branchX));
    const end = far - direction * g.radius;
    const bus = group.length > 1;
    if (Math.abs(far - x) > g.pitch) {
      stroke(
        `M${x + direction * 6} ${y}H${end - direction}`,
        row,
        "gap",
        !bus && focus.has(group[0].id),
      );
    }
    if (bus) stroke(`M${x} ${y}H${end}`, row, "bus", false);
    const drops = new Map<number, Edge[]>();
    for (const edge of group) {
      const position = branchX(edge);
      const edges = drops.get(position) ?? [];
      edges.push(edge);
      drops.set(position, edges);
    }
    for (const [position, edges] of drops) {
      const active = edges.find((edge) => focus.has(edge.id));
      const corner = position - direction * g.radius;
      const sweep = direction > 0;
      const arc = `A${g.radius} ${g.radius} 0 0 ${Number(sweep)}`;
      const full = !!active || !bus;
      // A shared dashed elbow joins the stem already drawn by a through-rail.
      const folded = edges.length > 1 && !active;
      const sharedStem = folded && stems[incoming ? "in" : "out"].has(position);
      const start = sharedStem ? `M${position} ${y - g.radius}` : `M${position} 0V${y - g.radius}`;
      const d = incoming
        ? `${start}${arc} ${corner} ${y}${full ? "H" + x : ""}`
        : `M${full ? x : corner} ${y}H${corner}${arc} ${position} ${y + g.radius}${sharedStem ? "" : "V" + height}`;
      stroke(d, active ?? edges[0], folded ? "fold" : "rail");
    }
  }

  const core = row.merged.find((lane) => focus.has(lane.id)) ?? row.merged[0];
  const active = focus.has(row.id) || row.merged.some((lane) => focus.has(lane.id));
  const endpoint = !active && row.edges.find((e) => e.kind === "in" && focus.has(e.id));
  const under =
    !active &&
    !endpoint &&
    row.edges.some((e) => e.kind === "v" && focus.has(e.id) && g.x(e.from) === x);
  return {
    base,
    overlay,
    x,
    cy,
    core,
    active,
    endpoint,
    under,
    radius: core ? 5.5 : row.color < 0 ? 4.5 : 4,
  };
}
