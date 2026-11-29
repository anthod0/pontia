import { describe, expect, it } from "vitest";
import { focusLanes, graphGeometry, layoutGraph } from "../../../src/components/chat/git/gitGraph";
import { drawRow, straightRails } from "../../../src/components/chat/git/gitGraphDrawing";

const commit = (sha: string, ...parents: string[]) => ({ sha, parents });
const branches = Array.from({ length: 8 }, (_, i) => String(i));
const octopus = [
  commit("merge", "root", ...branches),
  ...branches.map((sha) => commit(sha, "root")),
  commit("root"),
];
const rows = layoutGraph(octopus);

describe("commit graph", () => {
  it("keeps the first-parent rail and terminates it at the root", () => {
    const linear = layoutGraph([commit("head", "parent"), commit("parent")]);
    expect(linear.map((row) => [row.column, row.color, row.width])).toEqual([
      [0, -1, 1],
      [0, -1, 1],
    ]);
    expect(linear[1].after).toEqual([]);
    expect(focusLanes(linear[1]).size).toBe(0);
  });
  it("reuses a released slot without moving surviving branches or repeating its color", () => {
    const history = [
      commit("m", "a", "b", "c"),
      commit("b", "a"),
      commit("a", "root", "new"),
      commit("new"),
      commit("c", "root"),
      commit("root"),
    ];
    const [merge, , fork, tip, survivor, root] = layoutGraph(history);
    expect(fork.after[1]?.sha).toBe("new");
    expect(fork.merged[0].color).not.toBe(merge.merged[0].color);
    expect(tip.after[1]).toBeNull();
    expect(survivor.column).toBe(2);
    expect(root.after).toEqual([]);
    expect(layoutGraph(history.slice(0, 3))).toEqual(layoutGraph(history).slice(0, 3));
  });
  it("allocates six distinct colors and maximizes distance on reuse", () => {
    expect(rows[0].merged.map((lane) => lane.color)).toEqual([0, 1, 2, 3, 4, 5, 0, 1]);
    expect(focusLanes(rows[1])).toEqual(new Set([rows[0].merged[0].id]));
    expect(focusLanes(rows[0]).size).toBe(8);
  });
  it("chooses distance over rotation after reusing an interior slot", () => {
    const [, , merge] = layoutGraph([
      commit("m", "s", "a", "b", "c", "d", "e", "f", "g"),
      commit("b"),
      commit("s", "root", "h", "i"),
    ]);
    expect(merge.after[8]?.color).toBe(merge.after[2]?.color);
    expect(merge.after[8]?.color).not.toBe(merge.after[3]?.color);
  });
  it("tightens wide rails before folding and keeps narrow rails fixed", () => {
    expect([6, 7, 8, 12].map((n) => graphGeometry(n, false).pitch)).toEqual([14, 11, 10, 10]);
    expect(graphGeometry(7, false).width).toBe(86);
    expect(graphGeometry(12, false)).toMatchObject({ cap: 8, width: 86 });
    expect(graphGeometry(12, true)).toMatchObject({ pitch: 11, cap: 4, width: 49 });
  });
  it("shares a bus at the merge and fork, and singles out the focused elbow", () => {
    const focus = focusLanes(rows[8]);
    const geometry = graphGeometry(9, false);
    for (const row of [rows[0], rows.at(-1)!]) {
      const drawing = drawRow(row, geometry, 44, focus);
      expect(drawing.base.filter((s) => s.role === "bus").map((s) => s.color)).toEqual([-1]);
      expect(drawing.base.filter((s) => s.role === "gap")).toHaveLength(1);
      expect(drawing.overlay.map((s) => s.color)).toEqual([rows[8].color]);
    }
    expect(drawRow(rows[0], geometry, 44, focus).core.id).toBe(rows[8].id);
    expect(drawRow(rows.at(-1)!, geometry, 44, focus).endpoint).toMatchObject({ id: rows[8].id });
  });
  it("keeps the highlighted folded lane continuous across a header and another commit", () => {
    const g = graphGeometry(9, true);
    const focus = focusLanes(rows[8]);
    const slots = rows[0].after;
    expect(straightRails(slots, g, new Set()).filter((l) => l.folded)).toHaveLength(1);
    expect(straightRails(slots, g, focus).at(-1)).toMatchObject({
      active: true,
      folded: false,
      color: rows[8].color,
    });
    expect(drawRow(rows[7], g, 52, focus).under).toBe(true);
    expect(drawRow(rows[8], g, 52, focus).under).toBe(false);
    expect(drawRow(rows[0], g, 52, new Set()).base.filter((s) => s.role === "fold")).toHaveLength(
      1,
    );
  });
});
