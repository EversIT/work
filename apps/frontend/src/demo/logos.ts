import type { LogoOut } from '../api/generated/model';

/** Own logos of the demo, kept in this tab's memory like everything else there. */
const logos = new Map<
  string,
  { kind: string; id: string; version: number; blob: Blob }
>();

const key = (kind: string, id: string) => `${kind}/${id}`;

export function demoPutLogo(kind: string, id: string, blob: Blob): LogoOut {
  const version = Date.now();
  logos.set(key(kind, id), { kind, id, version, blob });
  return { kind, id, version };
}

export function demoDeleteLogo(kind: string, id: string) {
  logos.delete(key(kind, id));
}

export function demoListLogos(user = false): LogoOut[] {
  return [...logos.values()]
    .filter((l) => (l.kind === 'user') === user)
    .map(({ kind, id, version }) => ({
      kind,
      id,
      version,
    }));
}

/** The bytes behind `/api/v1/logos/{kind}/{id}`; `null` for a thing without a logo. */
export function demoLogoBlob(url: string): Blob | null {
  const m = /\/logos\/([^/]+)\/([^/?#]+)/.exec(url);
  return (m && logos.get(key(m[1], m[2]))?.blob) || null;
}

/** A board that has a logo from the start, so the demo shows what it looks like. */
let seeded = false;
export function seedDemoLogo(kind: string, id: string) {
  if (seeded) return;
  seeded = true;
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#1f845a"/><path d="M14 44V20h10l8 14 8-14h10v24h-8V32l-6 10h-8l-6-10v12z" fill="#fff"/></svg>';
  demoPutLogo(kind, id, new Blob([svg], { type: 'image/svg+xml' }));
}

// ---- shape libraries of the diagram editor ---------------------------------------------------

type DemoLibrary = {
  id: string;
  name: string;
  xml: string;
  shapes: number;
  version: number;
};
const libraries: DemoLibrary[] = [];

/** The shapes of a draw.io library file, or 0 when it is none. */
function countShapes(text: string): number {
  const m = /^\s*<mxlibrary>([^<]*)<\/mxlibrary>\s*$/.exec(text);
  try {
    const list: unknown = m && JSON.parse(m[1]);
    return Array.isArray(list) ? list.length : 0;
  } catch {
    return 0;
  }
}

export const demoLibraries = () =>
  libraries.map(({ id, name, shapes, version }) => ({
    id,
    name,
    shapes,
    version,
  }));

export async function demoAddLibrary(name: string, blob: Blob) {
  const xml = await blob.text();
  const shapes = countShapes(xml);
  if (!shapes) return null;
  const lib = {
    id: crypto.randomUUID(),
    name,
    xml,
    shapes,
    version: Date.now(),
  };
  libraries.push(lib);
  return { id: lib.id, name, shapes, version: lib.version };
}

export function demoDeleteLibrary(id: string) {
  const i = libraries.findIndex((l) => l.id === id);
  if (i >= 0) libraries.splice(i, 1);
}

export function demoLibraryBlob(url: string): Blob | null {
  const id = /\/shape-libraries\/([^/]+)\/content/.exec(url)?.[1];
  const lib = libraries.find((l) => l.id === id);
  return lib ? new Blob([lib.xml], { type: 'text/plain' }) : null;
}
