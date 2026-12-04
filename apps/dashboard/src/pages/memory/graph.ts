import type { MemoryGraph, MemoryView } from "../../api/types";

export interface Point {
  x: number;
  y: number;
}
export interface GraphNode extends Point {
  memory: MemoryView;
  radius: number;
  neighbors: Set<string>;
  group: string;
}
interface Cloud extends Point {
  key: string;
  title: string;
  nodes: GraphNode[];
  radius: number;
}

function relax(nodes: GraphNode[], byId: Map<string, GraphNode>) {
  const links = nodes.flatMap((a) =>
    [...a.neighbors]
      .filter((id) => id > a.memory.id && byId.get(id)?.group === a.group)
      .map((id) => [a, byId.get(id)!]),
  );
  if (!links.length) return;
  for (let pass = 0; pass < 100; pass++) {
    const cells = new Map<string, GraphNode[]>();
    for (const node of nodes) {
      node.x *= 0.992;
      node.y *= 0.992;
      const cx = Math.floor(node.x / 48),
        cy = Math.floor(node.y / 48);
      for (let x = cx - 1; x <= cx + 1; x++)
        for (let y = cy - 1; y <= cy + 1; y++) {
          for (const other of cells.get(x + "," + y) ?? []) {
            const dx = node.x - other.x,
              dy = node.y - other.y,
              distance = Math.hypot(dx, dy) || 0.01;
            const force =
              (Math.max(0, node.radius + other.radius + 25 - distance) * 0.2) / distance;
            node.x += dx * force;
            node.y += dy * force;
            other.x -= dx * force;
            other.y -= dy * force;
          }
        }
      const key = cx + "," + cy;
      if (!cells.has(key)) cells.set(key, []);
      cells.get(key)!.push(node);
    }
    for (const [a, b] of links) {
      const dx = b.x - a.x,
        dy = b.y - a.y,
        d = Math.hypot(dx, dy) || 1;
      const f = ((d - 46) / d) * 0.04;
      a.x += dx * f;
      a.y += dy * f;
      b.x -= dx * f;
      b.y -= dy * f;
    }
  }
}

// Move each memory into the neighboring community with the largest modularity gain.
function assignTopics(nodes: Map<string, GraphNode>, edgeCount: number) {
  const degreeSum = new Map<string, number>();
  for (const node of nodes.values()) {
    node.group = node.neighbors.size ? "topic:" + node.memory.id : "isolated";
    degreeSum.set(node.group, node.neighbors.size);
  }
  for (let pass = 0; pass < 20; pass++) {
    let moved = false;
    for (const node of nodes.values()) {
      const degree = node.neighbors.size;
      if (!degree) continue;
      const previous = node.group;
      degreeSum.set(previous, degreeSum.get(previous)! - degree);
      const counts = new Map<string, number>([[previous, 0]]);
      for (const id of node.neighbors) {
        const group = nodes.get(id)!.group;
        counts.set(group, (counts.get(group) ?? 0) + 1);
      }
      let best = -Infinity;
      for (const [group, connections] of counts) {
        const gain = connections - (degree * degreeSum.get(group)!) / (2 * edgeCount);
        if (gain > best) {
          best = gain;
          node.group = group;
        }
      }
      degreeSum.set(node.group, degreeSum.get(node.group)! + degree);
      moved ||= previous !== node.group;
    }
    if (!moved) break;
  }
}

function topicTitle(nodes: GraphNode[]) {
  const frequencies = new Map<string, number>();
  for (const node of nodes)
    for (const key of node.memory.keywords) frequencies.set(key, (frequencies.get(key) ?? 0) + 1);
  return [...frequencies]
    .sort((a, b) => b[1] - a[1])
    .slice(0, 2)
    .map(([key]) => key)
    .join(" · ");
}

export function graphLayout(data: MemoryGraph, grouping: "topic" | "workspace", mobile: boolean) {
  const nodes = new Map<string, GraphNode>();
  for (const memory of data.memories) {
    nodes.set(memory.id, { memory, neighbors: new Set(), radius: 0, group: "", x: 0, y: 0 });
  }
  const edges = data.edges.map(({ memory_a_id, memory_b_id }) => {
    const a = nodes.get(memory_a_id)!,
      b = nodes.get(memory_b_id)!;
    a.neighbors.add(b.memory.id);
    b.neighbors.add(a.memory.id);
    return {
      a,
      b,
      bend:
        [...(memory_a_id + memory_b_id)].reduce((hash, c) => (hash * 31 + c.charCodeAt(0)) | 0, 0) %
        2
          ? 0.09
          : -0.09,
    };
  });
  if (grouping === "topic") assignTopics(nodes, edges.length);
  const groups = new Map<string, Cloud>();
  for (const node of nodes.values()) {
    const m = node.memory;
    const title = grouping === "workspace" ? (m.workspace_id ?? "") : "";
    const key = grouping === "topic" ? node.group : "workspace:" + title;
    node.group = key;
    node.radius = Math.min(
      11.5,
      4 + 1.45 * Math.sqrt(node.neighbors.size) + (m.importance === "high" ? 1.3 : 0),
    );
    if (!groups.has(key)) groups.set(key, { key, title, nodes: [], x: 0, y: 0, radius: 0 });
    const cloud = groups.get(key)!;
    const i = cloud.nodes.length,
      angle = i * 2.39996,
      r = 19 * Math.sqrt(i);
    node.x = r * Math.cos(angle);
    node.y = r * Math.sin(angle);
    cloud.nodes.push(node);
  }
  const clouds = [...groups.values()];
  for (const cloud of clouds) {
    if (grouping === "topic" && cloud.key !== "isolated") cloud.title = topicTitle(cloud.nodes);
    relax(cloud.nodes, nodes);
    cloud.radius = Math.max(35, ...cloud.nodes.map((n) => Math.hypot(n.x, n.y) + n.radius + 21));
  }
  clouds.sort((a, b) => b.radius - a.radius);
  const placed: Cloud[] = [];
  for (const cloud of clouds) {
    for (let i = 0; ; i++) {
      cloud.x = i * 1.6 * Math.cos(i * 0.17) * (mobile ? 0.65 : 1.6);
      cloud.y = i * 1.6 * Math.sin(i * 0.17);
      if (
        placed.every((p) => Math.hypot(p.x - cloud.x, p.y - cloud.y) > p.radius + cloud.radius + 24)
      )
        break;
    }
    for (const n of cloud.nodes) {
      n.x += cloud.x;
      n.y += cloud.y;
    }
    placed.push(cloud);
  }
  return { nodes, edges, clouds };
}

export interface Rect extends Point {
  w: number;
  h: number;
}
export function placeLabels(
  candidates: {
    id: string;
    text: string;
    width: number;
    radius: number;
    x: number;
    y: number;
    pill: boolean;
  }[],
  occupied: Rect[],
  width: number,
  height: number,
) {
  const labels = [];
  for (const c of candidates) {
    const h = c.pill ? 22 : 16,
      w = c.width + (c.pill ? 24 : 4),
      gap = c.radius + 4;
    for (const [x, y] of [
      [c.x + gap, c.y - h / 2],
      [c.x - gap - w, c.y - h / 2],
      [c.x - w / 2, c.y + gap],
      [c.x - w / 2, c.y - gap - h],
    ]) {
      if (
        x < 0 ||
        y < 0 ||
        x + w > width ||
        y + h > height ||
        occupied.some(
          (r) => x < r.x + r.w + 1 && x + w + 1 > r.x && y < r.y + r.h + 1 && y + h + 1 > r.y,
        )
      )
        continue;
      const rect = { x, y, w, h };
      occupied.push(rect);
      labels.push({ ...c, ...rect });
      break;
    }
  }
  return labels;
}
