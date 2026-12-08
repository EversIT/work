'use client';

import dynamic from 'next/dynamic';

/**
 * The editor (Tiptap, ProseMirror, Yjs) is the heaviest code of the app and only needed once
 * an issue is open. It is split off, so boards and lists load without it, and fetched ahead
 * as soon as the browser is idle (`preloadEditors`), so opening an issue does not wait for it.
 */
const loadEditor = () => import('./rich-editor');
const loadCollab = () => import('./collab-field');

/** Holds the editor's place while its code arrives, so nothing below jumps. */
function Placeholder() {
  return (
    <div
      aria-hidden
      className="min-h-24 animate-pulse rounded-sm border border-border bg-surface-secondary"
    />
  );
}

export const RichEditor = dynamic(
  () => loadEditor().then((m) => m.RichEditor),
  {
    ssr: false,
    loading: Placeholder,
  },
);

export const CollabField = dynamic(
  () => loadCollab().then((m) => m.CollabField),
  {
    ssr: false,
    loading: Placeholder,
  },
);

let preloaded = false;

/** Fetches the editor code while nothing else happens. */
export function preloadEditors() {
  if (preloaded) return;
  preloaded = true;
  const run = () => {
    void loadEditor();
    void loadCollab();
  };
  if ('requestIdleCallback' in window) window.requestIdleCallback(run);
  else setTimeout(run, 2000);
}
