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

export const day = 86_400_000;
export const depthDays = 95;
export function memoryTime(memory: MemoryView) {
  return Date.parse(memory.occurred_at ?? memory.created_at);
}

export function graphLayout(data: MemoryGraph) {
  const nodes = new Map<string, GraphNode>();
  for (const memory of data.memories) {
    nodes.set(memory.id, { memory, neighbors: new Set(), radius: 0, group: "", x: 0, y: 0 });
  }
  const edges = data.edges.map(({ memory_a_id, memory_b_id }) => {
    const a = nodes.get(memory_a_id)!,
      b = nodes.get(memory_b_id)!;
    a.neighbors.add(b.memory.id);
    b.neighbors.add(a.memory.id);
    return { a, b };
  });
  assignTopics(nodes, edges.length);
  const groups = new Map<string, Cloud>();
  for (const node of nodes.values()) {
    const m = node.memory;
    const key = node.group;
    node.radius = Math.min(
      11.5,
      4 + 1.45 * Math.sqrt(node.neighbors.size) + (m.importance === "high" ? 1.3 : 0),
    );
    if (!groups.has(key)) groups.set(key, { key, title: "", nodes: [], x: 0, y: 0 });
    groups.get(key)!.nodes.push(node);
  }
  const topics = new Map<string, Cloud>();
  for (const group of groups.values()) {
    group.title = topicTitle(group.nodes);
    const key = group.key === "isolated" || !group.title ? group.key : group.title;
    const topic = topics.get(key);
    if (topic) {
      for (const node of group.nodes) {
        node.group = topic.key;
        topic.nodes.push(node);
      }
    } else {
      topics.set(key, group);
    }
  }
  const clouds = [...topics.values()];
  clouds.forEach((cloud, index) => {
    const angle = -Math.PI / 2 + (index * 2 * Math.PI) / clouds.length + 0.18;
    cloud.x = Math.cos(angle) * 430;
    cloud.y = Math.sin(angle) * 238;
    cloud.nodes.forEach((node, i) => {
      const a = i * 2.39996 + index,
        r = 18 + 15 * Math.sqrt(i);
      node.x = cloud.x + Math.cos(a) * r * 1.25;
      node.y = cloud.y + Math.sin(a) * r * 0.85;
    });
  });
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
    focused: boolean;
  }[],
  occupied: Rect[],
  width: number,
  height: number,
) {
  const labels = [];
  for (const c of candidates) {
    const h = 22,
      w = c.width + 24,
      gap = c.radius + 4;
    const positions = [
      [c.x + gap, c.y - h / 2],
      [c.x - gap - w, c.y - h / 2],
      [c.x - w / 2, c.y + gap],
      [c.x - w / 2, c.y - gap - h],
    ];
    if (c.focused) {
      const x = Math.max(0, Math.min(c.x - w / 2, width - w));
      for (let offset = gap; offset < height; offset += h + 2) {
        positions.push([x, c.y + offset], [x, c.y - offset - h]);
      }
    }
    for (const [x, y] of positions) {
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
