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

export function demoListLogos(): LogoOut[] {
  return [...logos.values()].map(({ kind, id, version }) => ({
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
