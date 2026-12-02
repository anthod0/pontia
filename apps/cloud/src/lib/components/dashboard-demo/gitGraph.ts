import type { DemoCommit } from "./mockData";

interface Edge {
  from: number;
  to: number;
  lane: number;
  half: "top" | "bottom" | "full";
}

export function historyRows(commits: DemoCommit[]) {
  const lanes: (string | null)[] = [];
  function allocate(hash: string) {
    const free = lanes.indexOf(null);
    const lane = free < 0 ? lanes.length : free;
    lanes[lane] = hash;
    return lane;
  }

  return commits.map((commit) => {
    const incoming = lanes.indexOf(commit.hash);
    const column = incoming < 0 ? allocate(commit.hash) : incoming;
    const edges: Edge[] = [];
    lanes.forEach((hash, lane) => {
      if (hash === commit.hash) {
        if (incoming >= 0) edges.push({ from: lane, to: column, lane, half: "top" });
        lanes[lane] = null;
      } else if (hash) {
        edges.push({ from: lane, to: lane, lane, half: "full" });
      }
    });
    commit.parents.forEach((hash, index) => {
      let lane = column;
      if (index === 0) {
        lanes[column] = hash;
      } else {
        const existing = lanes.indexOf(hash);
        lane = existing < 0 ? allocate(hash) : existing;
      }
      edges.push({ from: column, to: lane, lane, half: "bottom" });
    });
    return { commit, column, edges, rails: lanes.map((hash, lane) => (hash ? lane : null)) };
  });
}
