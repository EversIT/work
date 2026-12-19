/**
 * Where the draw.io editor is loaded from. The server reads `DRAWIO_URL` at runtime (default: the
 * public embed of diagrams.net; your own instance, e.g. the `jgraph/drawio` image; `off` turns
 * diagrams off) and hands the result to the browser as `window.__DRAWIO__`. Diagrams travel
 * between this page and the editor's frame as messages in the browser only.
 */
export const DEFAULT_DRAWIO_URL = 'https://embed.diagrams.net/';

/**
 * The shape libraries open in the editor's sidebar, as draw.io names them (`libs`). With these the
 * AWS icons (and Azure, Google Cloud, Kubernetes, network, rack, mockups, ...) are one click away;
 * every other library of draw.io stays reachable through "More shapes".
 */
export const DRAWIO_LIBRARIES = [
  'general',
  'basic',
  'arrows2',
  'flowchart',
  'uml',
  'er',
  'bpmn',
  'aws4',
  'aws3d',
  'azure',
  'gcp2',
  'kubernetes',
  'cisco19',
  'network',
  'rack',
  'mockups',
  'archimate3',
  'sysml',
  'ios',
  'android',
] as const;

/** A usable editor address (https, or http on this machine), without query; null when off. */
export function parseDrawioUrl(raw: string | undefined): string | null {
  const value = (raw ?? '').trim() || DEFAULT_DRAWIO_URL;
  if (value === 'off') return null;
  try {
    const url = new URL(value);
    const local = ['localhost', '127.0.0.1', '[::1]'].includes(url.hostname);
    if (url.protocol !== 'https:' && !(url.protocol === 'http:' && local))
      return null;
    url.search = '';
    url.hash = '';
    return url.toString();
  } catch {
    return null;
  }
}

/** The editor's address in this process: on the server from the environment, in the browser as handed over. */
export function drawioUrl(): string | null {
  if (typeof window === 'undefined')
    return parseDrawioUrl(process.env.DRAWIO_URL);
  return (window as { __DRAWIO__?: string | null }).__DRAWIO__ ?? null;
}

/** The origin the page may frame (for the Content-Security-Policy), or null. */
export function drawioOrigin(): string | null {
  const url = drawioUrl();
  return url ? new URL(url).origin : null;
}
