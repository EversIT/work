'use client';

import { useEffect, useRef } from 'react';
import { apiFetchStream } from '../api/stream';

export type ServerEvent =
  | {
      type: 'notification';
      id: string;
      kind: string;
      message: string;
      workspace_id: string | null;
      card_id: string | null;
      /** Alerts and incidents: what it is about, and the address to open. */
      resource_type?: string;
      resource_id?: string;
      url?: string;
      created_at: string;
    }
  /** The stream fell behind and dropped notifications: reload them. */
  | { type: 'resync' };

/**
 * Keeps a server-sent event stream open (SSE over fetch, so the bearer token can be sent) and
 * reconnects with backoff. The server ends every stream after a while, and messages sent while
 * disconnected are lost, so `onReconnect` runs after every reconnect: reload what the stream
 * keeps up to date.
 */
export function useLiveStream(
  url: string | null,
  onData: (data: string) => void,
  onReconnect?: () => void,
) {
  const handlers = useRef({ onData, onReconnect });
  useEffect(() => {
    handlers.current = { onData, onReconnect };
  });

  useEffect(() => {
    if (!url) return;
    const ctrl = new AbortController();
    let delay = 1000;
    let first = true;
    (async () => {
      while (!ctrl.signal.aborted) {
        if (!first) handlers.current.onReconnect?.();
        first = false;
        try {
          await apiFetchStream(url, ctrl.signal, (data) => {
            delay = 1000;
            handlers.current.onData(data);
          });
        } catch {
          /* fall through to reconnect */
        }
        if (ctrl.signal.aborted) return;
        await new Promise((r) => setTimeout(r, delay));
        delay = Math.min(delay * 2, 30000);
      }
    })();
    return () => ctrl.abort();
  }, [url]);
}

/** Subscribes to the caller's own realtime stream. */
export function useServerEvents(
  onEvent: (e: ServerEvent) => void,
  onReconnect?: () => void,
) {
  useLiveStream(
    '/api/v1/events',
    (data) => {
      try {
        onEvent(JSON.parse(data) as ServerEvent);
      } catch {
        /* ignore malformed frames */
      }
    },
    onReconnect,
  );
}
