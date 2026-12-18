// A flowchart from the server (nodes and links) as the XML draw.io opens. The layout is a plain
// layered one: every node goes one level below its first predecessor, loops are cut where they
// close, nodes of one level stand side by side.

export type DiagramNode = { id: string; label: string; shape: string };
export type DiagramEdge = { from: string; to: string; label?: string | null };
export type DiagramSpec = {
  direction: string;
  nodes: DiagramNode[];
  edges: DiagramEdge[];
};

const W = 160;
const H = 60;
const GAP_X = 50;
const GAP_Y = 70;

const STYLE: Record<string, { style: string; w: number; h: number }> = {
  process: {
    style:
      'rounded=1;whiteSpace=wrap;html=1;arcSize=12;fillColor=#dae8fc;strokeColor=#6c8ebf;',
    w: W,
    h: H,
  },
  decision: {
    style:
      'rhombus;whiteSpace=wrap;html=1;fillColor=#fff2cc;strokeColor=#d6b656;',
    w: W + 20,
    h: H + 30,
  },
  terminal: {
    style:
      'rounded=1;whiteSpace=wrap;html=1;arcSize=50;fillColor=#d5e8d4;strokeColor=#82b366;',
    w: W,
    h: H,
  },
  circle: {
    style:
      'ellipse;whiteSpace=wrap;html=1;fillColor=#e1d5e7;strokeColor=#9673a6;',
    w: H + 20,
    h: H + 20,
  },
};

const escapeXml = (s: string) =>
  s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');

/** The level of every node: the longest way from a start, ignoring links that go back. */
export function levels(spec: DiagramSpec): Map<string, number> {
  const ids = spec.nodes.map((n) => n.id);
  const out = new Map<string, string[]>(ids.map((i) => [i, []]));
  const incoming = new Map<string, number>(ids.map((i) => [i, 0]));
  for (const e of spec.edges) {
    out.get(e.from)?.push(e.to);
    incoming.set(e.to, (incoming.get(e.to) ?? 0) + 1);
  }
  // Depth-first from the starts (nodes nobody points to, else the first node): a link to a node
  // that is still on the way is a loop and does not count.
  const level = new Map<string, number>();
  const onPath = new Set<string>();
  const visit = (id: string, at: number) => {
    if (onPath.has(id)) return;
    if ((level.get(id) ?? -1) >= at) return;
    level.set(id, at);
    onPath.add(id);
    for (const next of out.get(id) ?? []) visit(next, at + 1);
    onPath.delete(id);
  };
  const starts = ids.filter((i) => (incoming.get(i) ?? 0) === 0);
  for (const s of starts.length ? starts : ids.slice(0, 1)) visit(s, 0);
  for (const id of ids) if (!level.has(id)) visit(id, 0);
  return level;
}

/** The draw.io XML (`mxGraphModel`) of the diagram. */
export function drawioXml(spec: DiagramSpec): string {
  const level = levels(spec);
  const rows = new Map<number, DiagramNode[]>();
  for (const n of spec.nodes) {
    const l = level.get(n.id) ?? 0;
    rows.set(l, [...(rows.get(l) ?? []), n]);
  }
  const across = spec.direction === 'LR';
  const size = (n: DiagramNode) => STYLE[n.shape] ?? STYLE.process;
  // The widest level decides the middle line the others are centred on.
  const extent = (list: DiagramNode[]) =>
    list.reduce(
      (sum, n) => sum + (across ? size(n).h : size(n).w) + GAP_X,
      -GAP_X,
    );
  const widest = Math.max(...[...rows.values()].map(extent), 0);
  const depth = (l: number) =>
    [...rows.entries()]
      .filter(([k]) => k < l)
      .reduce(
        (sum, [, list]) =>
          sum +
          Math.max(...list.map((n) => (across ? size(n).w : size(n).h))) +
          GAP_Y,
        0,
      );
  const cells: string[] = [];
  const key = (id: string) => `n-${id.replace(/[^A-Za-z0-9_-]/g, '_')}`;
  for (const [l, list] of [...rows.entries()].sort((a, b) => a[0] - b[0])) {
    let along = (widest - extent(list)) / 2 + 20;
    for (const n of list) {
      const s = size(n);
      const x = across ? depth(l) + 20 : along;
      const y = across ? along : depth(l) + 20;
      along += (across ? s.h : s.w) + GAP_X;
      cells.push(
        `<mxCell id="${key(n.id)}" value="${escapeXml(n.label)}" style="${s.style}" vertex="1" parent="1"><mxGeometry x="${Math.round(x)}" y="${Math.round(y)}" width="${s.w}" height="${s.h}" as="geometry"/></mxCell>`,
      );
    }
  }
  spec.edges.forEach((e, i) => {
    cells.push(
      `<mxCell id="e-${i}" value="${escapeXml(e.label ?? '')}" style="edgeStyle=orthogonalEdgeStyle;rounded=1;html=1;endArrow=block;endFill=1;" edge="1" parent="1" source="${key(e.from)}" target="${key(e.to)}"><mxGeometry relative="1" as="geometry"/></mxCell>`,
    );
  });
  return `<mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/>${cells.join('')}</root></mxGraphModel>`;
}
