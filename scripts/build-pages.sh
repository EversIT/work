#!/usr/bin/env bash
# Builds the GitHub Pages site into dist/pages: the docs at its root and the demo as static files
# below demo/ (English) and demo/de/ (German). The demo is the real frontend in demo mode: every
# page is rendered at build time, every API call is answered in the browser from made-up data.
#
#   DOCS_BASE  the path the site is served under (`/<repo>/` for a project site, `/` with a domain)
#
# Needs the generated API client (`npx nx run frontend:orval`).
set -euo pipefail

BASE="${DOCS_BASE:-/}"
case "$BASE" in */) ;; *) BASE="$BASE/" ;; esac
ROOT="${BASE%/}/demo"
OUT=dist/pages

rm -rf "$OUT"
DOCS_BASE="$BASE" DOCS_DEMO_PATH=demo/ npx nx run docs:build --skip-nx-cache
cp -R dist/apps/docs "$OUT"

for lang in en de; do
  sub=""
  [ "$lang" = en ] || sub="/$lang"
  rm -rf "dist/demo-$lang"
  (
    cd apps/frontend
    STATIC_EXPORT=1 DEMO_MODE=true STATIC_LOCALE="$lang" \
      NEXT_BASE_PATH="$ROOT$sub" NEXT_PUBLIC_DEMO_ROOT="$ROOT" \
      NEXT_DIST_DIR="../../dist/demo-$lang" \
      ../../node_modules/.bin/next build
  )
  mkdir -p "$OUT/demo$sub"
  # The host's own 404 page (the docs') handles missing demo addresses.
  rm -f "dist/demo-$lang/404.html"
  cp -R "dist/demo-$lang/." "$OUT/demo$sub/"
done

# No Jekyll: folders that start with `_` (Next's `_next`) must be served as they are.
touch "$OUT/.nojekyll"
du -sh "$OUT"
