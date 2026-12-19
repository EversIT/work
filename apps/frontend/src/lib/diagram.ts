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

const GAP_X = 60;
const GAP_Y = 80;

const COLOURS: Record<string, string> = {
  process: 'fillColor=#dae8fc;strokeColor=#6c8ebf;',
  decision: 'fillColor=#fff2cc;strokeColor=#d6b656;',
  terminal: 'fillColor=#d5e8d4;strokeColor=#82b366;',
  circle: 'fillColor=#e1d5e7;strokeColor=#9673a6;',
};
const BASE = 'whiteSpace=wrap;html=1;fontSize=13;strokeWidth=1.5;';
const SHAPE: Record<string, string> = {
  process: 'rounded=1;arcSize=14;',
  decision: 'rhombus;',
  terminal: 'rounded=1;arcSize=50;',
  circle: 'ellipse;',
};

/** `aws:<icon>:<colour>` (an AWS service from the server): draw.io's resource icon of that service. */
function awsStyle(shape: string): string | null {
  const m = /^aws:([a-z0-9_]+):([0-9A-Fa-f]{6})$/.exec(shape);
  if (!m) return null;
  // People are not a service: draw.io has a shape of their own for them.
  if (m[1] === 'users')
    return `sketch=0;outlineConnect=0;fontColor=#232F3E;fillColor=#${m[2]};strokeColor=none;dashed=0;verticalLabelPosition=bottom;verticalAlign=top;align=center;html=1;fontSize=12;aspect=fixed;shape=mxgraph.aws4.users;`;
  return `sketch=0;outlineConnect=0;fontColor=#232F3E;fillColor=#${m[2]};strokeColor=#ffffff;dashed=0;verticalLabelPosition=bottom;verticalAlign=top;align=center;html=1;fontSize=12;fontStyle=0;aspect=fixed;shape=mxgraph.aws4.resourceIcon;resIcon=mxgraph.aws4.${m[1]};`;
}

/** The size of a node from its text: wide enough for short labels, wrapped (and taller) for long ones. */
function sizeOf(n: DiagramNode): { w: number; h: number; style: string } {
  const aws = awsStyle(n.shape);
  // An icon is a square; its name stands below it.
  if (aws) return { w: 64, h: 64, style: aws };
  const shape = SHAPE[n.shape] ? n.shape : 'process';
  const text = n.label.length * 8;
  let w = Math.min(200, Math.max(120, text + 40));
  let h = 56 + 18 * (Math.ceil(text / (w - 40)) - 1);
  if (shape === 'decision') {
    // A diamond has room for text only in its middle half.
    w = Math.round(w * 1.35);
    h = Math.round(h * 1.5);
  } else if (shape === 'circle') {
    w = h = Math.max(70, Math.min(w, 110));
  }
  return { w, h, style: SHAPE[shape] + BASE + COLOURS[shape] };
}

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

/** Nodes of a level in an order with few crossings: a few sweeps that put each at its neighbours' average place. */
function order(
  spec: DiagramSpec,
  rows: Map<number, DiagramNode[]>,
  level: Map<string, number>,
) {
  const levelsSorted = [...rows.keys()].sort((a, b) => a - b);
  const index = new Map<string, number>();
  const reindex = () =>
    rows.forEach((list) => list.forEach((n, i) => index.set(n.id, i)));
  reindex();
  const sweep = (forward: boolean) => {
    for (const l of forward ? levelsSorted : [...levelsSorted].reverse()) {
      const list = rows.get(l) ?? [];
      const score = (n: DiagramNode) => {
        const near = spec.edges
          .map((e) =>
            forward && e.to === n.id && (level.get(e.from) ?? 0) < l
              ? e.from
              : !forward && e.from === n.id && (level.get(e.to) ?? 0) > l
                ? e.to
                : null,
          )
          .filter((x): x is string => x !== null);
        if (!near.length) return index.get(n.id) ?? 0;
        return (
          near.reduce((sum, x) => sum + (index.get(x) ?? 0), 0) / near.length
        );
      };
      list.sort((a, b) => score(a) - score(b));
      reindex();
    }
  };
  for (let i = 0; i < 3; i++) {
    sweep(true);
    sweep(false);
  }
}

type Box = { x: number; y: number; w: number; h: number; service: boolean };

const isService = (shape: string) =>
  shape.startsWith('aws:') && !shape.startsWith('aws:users:');

/** The "AWS Cloud" frame around the services, unless something else would end up inside it. */
function cloudFrame(boxes: Box[]): string | null {
  const inside = boxes.filter((b) => b.service);
  if (inside.length < 2) return null;
  // Room for the frame's title above and for the names under the icons below.
  const x = Math.min(...inside.map((b) => b.x)) - 36;
  const y = Math.min(...inside.map((b) => b.y)) - 48;
  const right = Math.max(...inside.map((b) => b.x + b.w)) + 36;
  const bottom = Math.max(...inside.map((b) => b.y + b.h)) + 44;
  const stranger = boxes.some(
    (b) =>
      !b.service &&
      b.x < right &&
      b.x + b.w > x &&
      b.y < bottom &&
      b.y + b.h > y,
  );
  if (stranger) return null;
  const style =
    'sketch=0;outlineConnect=0;html=1;fontSize=13;fontStyle=1;fontColor=#232F3E;strokeColor=#232F3E;fillColor=none;verticalAlign=top;align=left;spacingLeft=30;container=0;dashed=0;shape=mxgraph.aws4.group;grIcon=mxgraph.aws4.group_aws_cloud_alt;';
  return `<mxCell id="cloud" value="AWS Cloud" style="${style}" vertex="1" parent="1"><mxGeometry x="${Math.round(x)}" y="${Math.round(y)}" width="${Math.round(right - x)}" height="${Math.round(bottom - y)}" as="geometry"/></mxCell>`;
}

/** The draw.io XML (`mxGraphModel`) of the diagram. */
export function drawioXml(spec: DiagramSpec): string {
  const level = levels(spec);
  const rows = new Map<number, DiagramNode[]>();
  for (const n of spec.nodes) {
    const l = level.get(n.id) ?? 0;
    rows.set(l, [...(rows.get(l) ?? []), n]);
  }
  order(spec, rows, level);
  const across = spec.direction === 'LR';
  const sizes = new Map(spec.nodes.map((n) => [n.id, sizeOf(n)]));
  const along = (n: DiagramNode) => {
    const z = sizes.get(n.id)!;
    return across ? z.h : z.w;
  };
  const thick = (n: DiagramNode) => {
    const z = sizes.get(n.id)!;
    return across ? z.w : z.h;
  };
  // Where each node sits along its level (the centre), first packed side by side and centred, then
  // pulled towards the average centre of its neighbours so that a branch hangs under its parent.
  const centre = new Map<string, number>();
  const pack = (list: DiagramNode[], wanted: (n: DiagramNode) => number) => {
    const sorted = list; // order is kept
    const place: number[] = [];
    let min = -Infinity;
    sorted.forEach((n, i) => {
      const half = along(n) / 2;
      const at = Math.max(wanted(n), min + half);
      place[i] = at;
      min = at + half + GAP_X;
    });
    // Shift back so that the group as a whole is as near to what was wanted as it can be.
    const drift =
      sorted.reduce((sum, n, i) => sum + (wanted(n) - place[i]), 0) /
      Math.max(sorted.length, 1);
    sorted.forEach((n, i) => centre.set(n.id, place[i] + Math.min(drift, 0)));
    // `drift` only pulls left: moving right could undo the gap already kept.
  };
  const sortedLevels = [...rows.keys()].sort((a, b) => a - b);
  for (const l of sortedLevels) {
    const list = rows.get(l) ?? [];
    const total = list.reduce((sum, n) => sum + along(n) + GAP_X, -GAP_X);
    let at = -total / 2;
    list.forEach((n) => {
      centre.set(n.id, at + along(n) / 2);
      at += along(n) + GAP_X;
    });
  }
  const near = (n: DiagramNode, down: boolean) => {
    const l = level.get(n.id) ?? 0;
    const xs = spec.edges
      .map((e) =>
        down && e.to === n.id && (level.get(e.from) ?? 0) < l
          ? e.from
          : !down && e.from === n.id && (level.get(e.to) ?? 0) > l
            ? e.to
            : null,
      )
      .filter((x): x is string => x !== null)
      .map((x) => centre.get(x) ?? 0);
    return xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null;
  };
  for (let pass = 0; pass < 4; pass++) {
    const down = pass % 2 === 0;
    for (const l of down ? sortedLevels : [...sortedLevels].reverse()) {
      const list = rows.get(l) ?? [];
      pack(list, (n) => near(n, down) ?? centre.get(n.id) ?? 0);
    }
  }
  const left = Math.min(
    ...spec.nodes.map((n) => (centre.get(n.id) ?? 0) - along(n) / 2),
  );
  // Across, a link's words stand between two nodes and need the room.
  const longest = Math.max(0, ...spec.edges.map((e) => e.label?.length ?? 0));
  const gap = across ? Math.max(GAP_Y, longest * 7 + 30) : GAP_Y;
  const depthOf = new Map<number, number>();
  let top = 0;
  for (const l of sortedLevels) {
    depthOf.set(l, top);
    top += Math.max(...(rows.get(l) ?? []).map(thick), 0) + gap;
  }
  const cells: string[] = [];
  const boxes: Box[] = [];
  const key = (id: string) => `n-${id.replace(/[^A-Za-z0-9_-]/g, '_')}`;
  for (const l of sortedLevels) {
    const rowThick = Math.max(...(rows.get(l) ?? []).map(thick), 0);
    for (const n of rows.get(l) ?? []) {
      const z = sizes.get(n.id)!;
      const a = (centre.get(n.id) ?? 0) - left - along(n) / 2 + 40;
      // Nodes of one level are centred on the level's middle line.
      const d = (depthOf.get(l) ?? 0) + (rowThick - thick(n)) / 2 + 40;
      const x = across ? d : a;
      const y = across ? a : d;
      boxes.push({ x, y, w: z.w, h: z.h, service: isService(n.shape) });
      cells.push(
        `<mxCell id="${key(n.id)}" value="${escapeXml(n.label)}" style="${z.style}" vertex="1" parent="1"><mxGeometry x="${Math.round(x)}" y="${Math.round(y)}" width="${z.w}" height="${z.h}" as="geometry"/></mxCell>`,
      );
    }
  }
  // Links leave and enter at the middle of the sides that face each other, so they run straight where
  // they can; a link that goes back leaves and enters on the same side and is routed around.
  const forward = across
    ? 'exitX=1;exitY=0.5;entryX=0;entryY=0.5;'
    : 'exitX=0.5;exitY=1;entryX=0.5;entryY=0;';
  const back = across
    ? 'exitX=0.5;exitY=1;entryX=0.5;entryY=1;'
    : 'exitX=1;exitY=0.5;entryX=1;entryY=0.5;';
  spec.edges.forEach((e, i) => {
    const goesBack = (level.get(e.to) ?? 0) <= (level.get(e.from) ?? 0);
    cells.push(
      `<mxCell id="e-${i}" value="${escapeXml(e.label ?? '')}" style="edgeStyle=orthogonalEdgeStyle;rounded=1;orthogonalLoop=1;jettySize=auto;html=1;fontSize=12;labelBackgroundColor=#ffffff;strokeWidth=1.5;endArrow=block;endFill=1;${goesBack ? back : forward}" edge="1" parent="1" source="${key(e.from)}" target="${key(e.to)}"><mxGeometry relative="1" as="geometry"/></mxCell>`,
    );
  });
  const cloud = cloudFrame(boxes);
  // First in the list, so it lies behind everything else.
  if (cloud) cells.unshift(cloud);
  return `<mxGraphModel grid="1" gridSize="10" page="0"><root><mxCell id="0"/><mxCell id="1" parent="0"/>${cells.join('')}</root></mxGraphModel>`;
}
