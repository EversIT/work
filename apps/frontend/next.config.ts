import type { NextConfig } from 'next';
import createNextIntlPlugin from 'next-intl/plugin';
const withNextIntl = createNextIntlPlugin();

// Optional path the app is served under; empty by default. It is fixed when the app is built.
const basePath = process.env.NEXT_BASE_PATH || '';
// The demo as static files (GitHub Pages): no server, every page rendered at build time.
const staticExport = process.env.STATIC_EXPORT === '1';

const nextConfig: NextConfig = {
  poweredByHeader: false,
  // The API goes through the rewrite of the proxy, which gives up after 30 s by default; a small
  // model on a CPU needs longer to write a rule (the backend allows it 180 s).
  experimental: { proxyTimeout: 180_000 },
  basePath: basePath || undefined,
  env: {
    NEXT_PUBLIC_BASE_PATH: basePath,
    NEXT_PUBLIC_STATIC_EXPORT: staticExport ? '1' : '',
  },
  // Next generates an AGENTS.md next to the app on `next dev`; this repo manages its own agent docs.
  agentRules: false,
  distDir: process.env.NEXT_DIST_DIR ?? '../../dist/apps/frontend',
  output: staticExport ? 'export' : 'standalone',
  // Static hosts serve `page/index.html` for `page/`.
  trailingSlash: staticExport || undefined,
  images: staticExport ? { unoptimized: true } : undefined,
  cacheMaxMemorySize: 12 * 1024 * 1024,
  // A static host sets no headers; the real app sends them.
  headers: staticExport ? undefined : headers,
};

async function headers() {
  const common = [
    { key: 'X-Content-Type-Options', value: 'nosniff' },
    { key: 'Referrer-Policy', value: 'strict-origin-when-cross-origin' },
    {
      key: 'Permissions-Policy',
      value: 'camera=(), microphone=(), geolocation=()',
    },
    {
      key: 'Strict-Transport-Security',
      value: 'max-age=63072000; includeSubDomains',
    },
  ];
  // The pages of apps (see the bridge): the back end serves them with their own policy, and work's
  // own pages frame them. Everything else must not be framed.
  const appPages = 'api/v1/apps/:installation/ui/:path*';
  return [
    {
      // The Content-Security-Policy is set per request in `src/proxy.ts` (it carries a nonce).
      source: '/:path((?!api/v1/apps/[^/]+/ui/).*)',
      headers: [{ key: 'X-Frame-Options', value: 'DENY' }, ...common],
    },
    {
      source: `/${appPages}`,
      headers: [{ key: 'X-Frame-Options', value: 'SAMEORIGIN' }, ...common],
    },
  ];
}

export default withNextIntl(nextConfig);
