'use client';

import { Spinner } from '@heroui/react';
import { Shapes, X } from 'lucide-react';
import { useLocale, useTranslations } from 'next-intl';
import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { apiFetchBlob } from '../../api/blob';
import { DRAWIO_LIBRARIES, drawioUrl } from '../../lib/drawio';
import { libraryParam, useShapeLibraries } from '../../lib/shape-libraries';

/** A PNG data URI that carries its diagram (draw.io's `xmlpng`), as a file to upload. */
export function pngFromDataUri(uri: string): Blob | null {
  const m = /^data:image\/png;base64,([A-Za-z0-9+/=]+)$/.exec(uri);
  if (!m) return null;
  const bytes = Uint8Array.from(atob(m[1]), (c) => c.charCodeAt(0));
  return new Blob([bytes], { type: 'image/png' });
}

type Message =
  | { event: 'init' }
  | { event: 'save'; exit?: boolean }
  | { event: 'export'; data: string }
  | { event: 'exit' }
  | {
      event: 'remoteInvoke';
      funtionName?: string;
      functionArgs?: unknown[];
      msgMarkers?: unknown;
    }
  | { event: string };

/**
 * The draw.io editor over the page, in the app: it opens with the diagram (a PNG that carries its
 * source) and hands back a new PNG on "Save & exit". Nothing leaves the browser on the way: the
 * frame and this page talk through `postMessage`, and only with each other.
 */
export function DrawioDialog({
  png,
  xml,
  onSave,
  onClose,
}: {
  /** The diagram to edit, as a PNG data URI; none for a new one. */
  png?: string;
  /** A new diagram that is already drawn (the AI's), as draw.io XML. */
  xml?: string;
  /** Stores the new PNG; throws when that failed (the editor then stays open). */
  onSave: (png: Blob) => Promise<void>;
  onClose: () => void;
}) {
  const t = useTranslations('editor');
  const locale = useLocale();
  const frame = useRef<HTMLIFrameElement>(null);
  const [ready, setReady] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failed, setFailed] = useState(false);
  const { libraries, ready: librariesReady } = useShapeLibraries();
  const base = drawioUrl();
  const origin = base ? new URL(base).origin : null;
  const dark =
    typeof document !== 'undefined' &&
    (document.documentElement.classList.contains('dark') ||
      document.documentElement.dataset.theme === 'dark');
  // The editor opens once the admin's libraries are known: they are part of its address.
  const src =
    base && librariesReady
      ? `${base}?${new URLSearchParams({
          embed: '1',
          proto: 'json',
          spin: '1',
          saveAndExit: '1',
          noSaveBtn: '1',
          // "More shapes" opens every library of draw.io; these are in the sidebar from the start.
          libraries: '1',
          libs: DRAWIO_LIBRARIES.join(';'),
          lang: locale,
          ui: dark ? 'dark' : 'kennedy',
        })}${
          // The admin's own libraries: the editor asks this page for their content (below). The
          // editor reads its address as it stands, so this value is encoded once and added as is.
          libraries.length ? `&clibs=${libraryParam(libraries)}` : ''
        }`
      : null;

  // The latest callbacks, for the one message listener.
  const latest = useRef({ png, xml, onSave, onClose });
  useEffect(() => {
    latest.current = { png, xml, onSave, onClose };
  });

  useEffect(() => {
    if (!origin) return;
    const post = (msg: object) =>
      frame.current?.contentWindow?.postMessage(JSON.stringify(msg), origin);
    let exitAfterSave = true;
    const onMessage = async (e: MessageEvent) => {
      // Only the editor in our own frame, from its own origin.
      if (e.source !== frame.current?.contentWindow || e.origin !== origin)
        return;
      if (typeof e.data !== 'string') return;
      let msg: Message;
      try {
        msg = JSON.parse(e.data) as Message;
      } catch {
        return;
      }
      if (msg.event === 'init') {
        setReady(true);
        // The editor may ask this page for what it cannot fetch itself: the admin's libraries.
        post({ action: 'remoteInvokeReady' });
        const current = latest.current.png;
        post({
          action: 'load',
          autosave: 0,
          ...(current
            ? { xmlpng: current }
            : { xml: latest.current.xml ?? '' }),
        });
      } else if (msg.event === 'save') {
        // "Save & exit" closes; Ctrl+S only saves.
        exitAfterSave = (msg as { exit?: boolean }).exit === true;
        // The picture with the diagram inside, so it can be opened again later. Transparent: the
        // page draws it in the colours of light or dark mode (`.rich-diagram`).
        post({
          action: 'export',
          format: 'xmlpng',
          spinKey: 'saving',
          border: 8,
          transparent: true,
        });
      } else if (msg.event === 'export') {
        const blob = pngFromDataUri((msg as { data: string }).data);
        setSaving(true);
        setFailed(false);
        try {
          if (!blob) throw new Error('not a png');
          await latest.current.onSave(blob);
          if (exitAfterSave) latest.current.onClose();
          else post({ action: 'status', modified: false });
        } catch {
          setFailed(true);
          post({ action: 'spinner', show: false });
        } finally {
          setSaving(false);
        }
      } else if (msg.event === 'remoteInvoke') {
        // Library content, sent with this page's own token, never through a public link.
        const call = msg as Extract<Message, { event: 'remoteInvoke' }>;
        const url = String(call.functionArgs?.[0] ?? '');
        const reply = (extra: object) =>
          post({
            action: 'remoteInvokeResponse',
            msgMarkers: call.msgMarkers,
            ...extra,
          });
        if (
          call.funtionName !== 'getFileContent' ||
          !/^\/api\/v1\/shape-libraries\/[0-9a-f-]{36}\/content(\?v=\d+)?$/.test(
            url,
          )
        ) {
          reply({ error: { errResp: 'not allowed' } });
        } else {
          try {
            const text = await (await apiFetchBlob(url)).text();
            reply({ resp: [text] });
          } catch {
            reply({ error: { errResp: 'not found' } });
          }
        }
      } else if (msg.event === 'exit') {
        latest.current.onClose();
      }
    };
    window.addEventListener('message', onMessage);
    return () => window.removeEventListener('message', onMessage);
  }, [origin]);

  if (!src) return null;
  return createPortal(
    // Above every dialog: the issue dialog must not take the clicks away from the editor.
    <div
      className="fixed inset-0 z-(--z-editor-popup) flex flex-col bg-black/40 p-2 backdrop-blur-[2px] md:p-5"
      data-react-aria-top-layer=""
      data-testid="drawio-dialog"
    >
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl border border-border bg-surface shadow-2xl">
        <div className="flex items-center gap-3 border-b border-separator px-4 py-2.5">
          <span className="flex size-7 items-center justify-center rounded-lg bg-[#f08705] text-white">
            <Shapes size={15} />
          </span>
          <div className="min-w-0 flex-1">
            <p className="text-sm font-semibold">{t('diagramTitle')}</p>
            <p className="truncate text-xs text-muted">
              {failed ? (
                <span className="text-danger">{t('diagramFailed')}</span>
              ) : saving ? (
                t('diagramSaving')
              ) : (
                t('diagramHint')
              )}
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t('closeDiagram')}
            title={t('closeDiagram')}
            className="flex size-8 items-center justify-center rounded-lg text-muted hover:bg-default hover:text-foreground"
            data-testid="drawio-close"
          >
            <X size={18} />
          </button>
        </div>
        <div className="relative min-h-0 flex-1">
          {!ready && (
            <div className="absolute inset-0 flex items-center justify-center">
              <Spinner aria-label={t('diagramTitle')} />
            </div>
          )}
          <iframe
            ref={frame}
            src={src}
            title={t('diagramTitle')}
            className="size-full border-0"
            // The editor runs scripts and opens its own dialogs; it may not navigate this page.
            sandbox="allow-scripts allow-same-origin allow-popups allow-forms allow-downloads allow-modals"
            data-testid="drawio-frame"
          />
        </div>
      </div>
    </div>,
    document.body,
  );
}
