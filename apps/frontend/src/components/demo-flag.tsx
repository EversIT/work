import { isDemo } from '../demo';
import { drawioUrl } from '../lib/drawio';

/**
 * Hands the server's runtime settings to the browser before any app script runs:
 * `window.__DEMO__` (demo mode) and `window.__DRAWIO__` (where the diagram editor lives).
 */
export function DemoFlag({ nonce }: { nonce?: string }) {
  // JSON, with `<` escaped, so the value cannot end the script.
  const drawio = JSON.stringify(drawioUrl()).replace(/</g, '\\u003c');
  const flags = `${isDemo() ? 'window.__DEMO__=true;' : ''}window.__DRAWIO__=${drawio};`;
  return <script nonce={nonce} dangerouslySetInnerHTML={{ __html: flags }} />;
}
