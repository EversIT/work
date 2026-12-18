'use client';

import { YjsEditor } from '@slate-yjs/core';
import { useRemoteCursorOverlayPositions } from '@slate-yjs/react';
import { CheckIcon, LoaderCircleIcon } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { createPlateEditor, createPlatePlugin, Plate } from 'platejs/react';
import { Fragment, useCallback, useEffect, useRef, useState } from 'react';
import { initials, type Peer } from '../../lib/presence';
import type { People } from '../../lib/people';
import { cleanDoc, isEmptyDoc, sameDoc, toDoc, type Doc } from '../../lib/rich';
import { collabPlugin, ensureBlockIds } from '../editor/collab-plugin';
import { editorPlugins } from '../editor/editor-kit';
import {
  CollabClient,
  cardEndpoints,
  sharedRoot,
  type CollabEndpoints,
  type CollabStatus,
} from './collab-client';
import { RichView } from './rich-view';
import { aiEditor } from './ai-writing';
import { EditorFrame, type UploadImage } from './rich-editor';

const SAVE_AFTER_MS = 1500;

type Labels = Record<
  | 'live'
  | 'offline'
  | 'connecting'
  | 'saving'
  | 'saved'
  | 'placeholder'
  | 'placeholderMention',
  string
> & { alsoEditing: (names: string) => string };
type SaveState = 'idle' | 'saving' | 'saved';

/** Where the shared document lives: a rich field of a card, or any document with its own endpoints. */
type Target =
  | { cardId: string; slug: string; endpoints?: never; docKey?: never }
  | {
      endpoints: CollabEndpoints;
      /** Names the document; a new key starts a new session. */
      docKey: string;
      cardId?: never;
      slug?: never;
    };

/**
 * A rich-text document that several people can edit at once: a field of a card, or a wiki page.
 * Edits travel through the shared Yjs document; the document's JSON is also saved (`onSave`) a
 * moment after the last local edit, so the stored text, the API and searches stay current.
 * People who may not edit see the saved content.
 *
 * `page` is the look of a wiki page: no label above it, a tall editor and a toolbar that stays in
 * view while scrolling.
 */
export function CollabField({
  label,
  value,
  canWrite,
  onSave,
  page = false,
  people,
  uploadImage,
  flushRef,
  ...target
}: {
  label: string;
  value: unknown;
  canWrite: boolean;
  /** Saves the document as the editor's own save (see `collab_keep` / `keep_collab`). */
  onSave: (doc: Doc | null) => Promise<void>;
  page?: boolean;
  /** Offers these people after `@`. */
  people?: People;
  /** Offers "insert image" in the toolbar. */
  uploadImage?: UploadImage;
  /** Filled with a function that saves what was typed and waits for it. */
  flushRef?: { current: (() => Promise<void>) | null };
} & Target) {
  const endpoints =
    target.endpoints ?? cardEndpoints(target.cardId, target.slug);
  const docKey = target.docKey ?? `card:${target.cardId}:${target.slug}`;
  const t = useTranslations('rich');
  // Bumped when the field was changed outside the editor: a new session then starts from the
  // card's current content (a new key gives a fresh session with fresh state).
  const [generation, setGeneration] = useState(0);
  const reset = useCallback(() => setGeneration((g) => g + 1), []);
  if (!canWrite) {
    return (
      <div>
        <p className="mb-1 text-xs font-semibold text-muted">{label}</p>
        {isEmptyDoc(value) ? (
          <p className="text-sm text-muted">{t('empty')}</p>
        ) : (
          <RichView value={value} />
        )}
      </div>
    );
  }
  const text: Labels = {
    live: t('live'),
    offline: t('offline'),
    connecting: t('connecting'),
    saving: t('saving'),
    saved: t('saved'),
    placeholder: t('placeholder'),
    placeholderMention: t('placeholderMention'),
    alsoEditing: (names) => t('alsoEditing', { names }),
  };
  return (
    <Session
      key={`${docKey}#${generation}`}
      aiKey={docKey}
      label={label}
      endpoints={endpoints}
      value={value}
      onSave={onSave}
      onReset={reset}
      text={text}
      page={page}
      people={people}
      uploadImage={uploadImage}
      flushRef={flushRef}
    />
  );
}

function Session({
  aiKey,
  label,
  endpoints,
  value,
  onSave,
  onReset,
  text,
  page,
  people,
  uploadImage,
  flushRef,
}: {
  aiKey: string;
  label: string;
  endpoints: CollabEndpoints;
  value: unknown;
  onSave: (doc: Doc | null) => Promise<void>;
  onReset: () => void;
  text: Labels;
  page: boolean;
  people?: People;
  uploadImage?: UploadImage;
  flushRef?: { current: (() => Promise<void>) | null };
}) {
  // A session belongs to one document (the key of this component says which), so the endpoints
  // of the first render are the ones; later renders pass equal, new objects.
  const [ends] = useState(endpoints);
  const [client, setClient] = useState<CollabClient | null>(null);
  const [status, setStatus] = useState<CollabStatus>('connecting');
  const [saved, setSaved] = useState<SaveState>('idle');
  const [peers, setPeers] = useState<Peer[]>([]);
  // The seed is read when a session starts, not on every render.
  const valueRef = useRef(value);
  useEffect(() => {
    valueRef.current = value;
  });

  useEffect(() => {
    let cancelled = false;
    const c = new CollabClient(ends, () => toDoc(valueRef.current), {
      onStatus: (s) => !cancelled && setStatus(s),
      onReset: () => !cancelled && onReset(),
      onLocalChange: () => !cancelled && setSaved('idle'),
      onPeers: (p) => !cancelled && setPeers(p),
    });
    c.start().then(
      () => (cancelled ? c.stop() : setClient(c)),
      () => !cancelled && setStatus('offline'),
    );
    return () => {
      cancelled = true;
      c.stop();
    };
  }, [ends, onReset]);

  if (!client) {
    return (
      <div>
        <p className="mb-1 text-xs font-semibold text-muted">{label}</p>
        <div
          className="min-h-24 rounded-sm border border-field-border p-3 text-sm text-muted"
          aria-busy
        >
          {status === 'offline' ? text.offline : text.connecting}
        </div>
      </div>
    );
  }
  return (
    <Editing
      aiKey={aiKey}
      stored={valueRef}
      label={label}
      client={client}
      status={status}
      saved={saved}
      setSaved={setSaved}
      onSave={onSave}
      peers={peers}
      text={text}
      page={page}
      people={people}
      uploadImage={uploadImage}
      flushRef={flushRef}
    />
  );
}

function Editing({
  aiKey,
  stored,
  label,
  client,
  status,
  saved,
  setSaved,
  onSave,
  peers,
  text,
  page,
  people,
  uploadImage,
  flushRef,
}: {
  aiKey: string;
  /** What the card or page holds now; a save that would not change it is skipped. */
  stored: { current: unknown };
  label: string;
  client: CollabClient;
  status: CollabStatus;
  saved: SaveState;
  setSaved: (s: SaveState) => void;
  onSave: (doc: Doc | null) => Promise<void>;
  peers: Peer[];
  text: Labels;
  page: boolean;
  people?: People;
  uploadImage?: UploadImage;
  flushRef?: { current: (() => Promise<void>) | null };
}) {
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // The parent re-renders often and passes a new function each time; saving must not restart.
  const onSaveRef = useRef(onSave);
  useEffect(() => {
    onSaveRef.current = onSave;
  });

  // The editor is bound to the shared Yjs text: edits go into the Yjs document (and from there to
  // the server), the others' edits come back the same way. Undo only takes back our own edits.
  // Our caret goes into the awareness as `cursor`; the others' name and colour come from the
  // server (`user`), never from what they send.
  const [editor] = useState(() =>
    createPlateEditor({
      plugins: [
        ...editorPlugins({
          document: page,
          placeholder: people ? text.placeholderMention : text.placeholder,
        }),
        collabPlugin(sharedRoot(client.doc), client.awareness),
        // The others' carets, over the text (inside the editor, where Slate's context is).
        createPlatePlugin({
          key: 'remote-carets',
          render: { afterEditable: RemoteCarets },
        }),
      ],
    }),
  );
  useEffect(() => {
    const yjs = editor as unknown as YjsEditor;
    YjsEditor.connect(yjs);
    // A block can only be dragged (or picked) with an id. Stored documents have none, and a block
    // split from one without an id has none either: give them ids now, shared with the others.
    ensureBlockIds(editor);
    return () => YjsEditor.disconnect(yjs);
  }, [editor]);
  useEffect(() => aiEditor.name(aiKey, editor), [aiKey, editor]);

  const saveRef = useRef<() => Promise<void>>(async () => undefined);
  useEffect(() => {
    saveRef.current = async () => {
      clearTimeout(timer.current);
      if (!client.hasUnsavedEdits()) return;
      client.setUnsaved(false);
      const doc = cleanDoc(editor.children as unknown as Doc);
      // Opening the editor normalizes the document (an empty line after a closing table, …):
      // that reaches the others through Yjs, but is no change worth storing as a new version.
      if (sameDoc(doc, stored.current)) return;
      setSaved('saving');
      try {
        await client.push(); // everything typed is on the server before the card is written
        await onSaveRef.current(isEmptyDoc(doc) ? null : doc);
        setSaved('saved');
      } catch {
        client.setUnsaved(true); // try again with the next edit or blur
        setSaved('idle');
      }
    };
  }, [client, editor, setSaved, stored]);

  useEffect(() => {
    if (!flushRef) return;
    flushRef.current = () => saveRef.current();
    return () => {
      flushRef.current = null;
    };
  }, [flushRef]);

  // Leaving the page or the card must not lose the last edits.
  useEffect(() => {
    const flush = saveRef;
    return () => {
      if (client.hasUnsavedEdits()) void flush.current();
    };
  }, [client]);

  const connection =
    status === 'live'
      ? text.live
      : status === 'offline'
        ? text.offline
        : text.connecting;
  const saving =
    saved === 'saving' ? text.saving : saved === 'saved' ? text.saved : '';
  const fullStatus = saving ? `${connection} · ${saving}` : connection;
  const state = (
    <>
      <Peers peers={peers} label={text.alsoEditing} />
      {page ? (
        // In a page's toolbar, where room is short: a dot for the connection, a mark for saving;
        // the words for the tooltip and screen readers.
        <p
          className="flex items-center gap-1.5 whitespace-nowrap text-xs text-muted"
          title={fullStatus}
          aria-live="polite"
          data-testid="collab-status"
        >
          <span
            aria-hidden
            className={`size-2 rounded-full ${
              status === 'live'
                ? 'bg-success shadow-[0_0_0_3px_color-mix(in_srgb,var(--success)_20%,transparent)]'
                : status === 'offline'
                  ? 'bg-danger'
                  : 'animate-pulse bg-warning'
            }`}
          />
          <span aria-hidden>{connection}</span>
          {saved === 'saving' && (
            <LoaderCircleIcon aria-hidden className="size-3.5 animate-spin" />
          )}
          {saved === 'saved' && (
            <CheckIcon aria-hidden className="size-3.5 text-success" />
          )}
          <span className="sr-only">{fullStatus}</span>
        </p>
      ) : (
        <p
          className="text-xs whitespace-nowrap text-muted"
          aria-live="polite"
          data-testid="collab-status"
        >
          {fullStatus}
        </p>
      )}
    </>
  );

  return (
    <div data-testid={`collab-${label}`}>
      {/* A page shows the state in its toolbar; a field above its frame, beside its label. */}
      {page ? (
        <p className="sr-only">{label}</p>
      ) : (
        <div className="mb-1 flex items-center justify-between">
          <p className="text-xs font-semibold text-muted">{label}</p>
          <div className="flex items-center gap-2">{state}</div>
        </div>
      )}
      <Plate
        editor={editor}
        onValueChange={() => {
          if (!client.hasUnsavedEdits()) return; // a change that came from somebody else
          clearTimeout(timer.current);
          timer.current = setTimeout(
            () => void saveRef.current(),
            SAVE_AFTER_MS,
          );
        }}
      >
        <EditorFrame
          editor={editor}
          label={label}
          page={page}
          history={false}
          people={people}
          uploadImage={uploadImage}
          onBlur={() => void saveRef.current()}
          status={page ? state : undefined}
          placeholder={people ? text.placeholderMention : text.placeholder}
        />
      </Plate>
    </div>
  );
}

type CaretData = { name?: unknown; color?: unknown };

/**
 * The others' carets and selections, drawn over the text. The name is drawn by CSS from
 * `data-name`, so it is not part of the editor's text: it cannot be selected or copied.
 */
function RemoteCarets() {
  const box = useRef<HTMLDivElement>(null);
  const [cursors] = useRemoteCursorOverlayPositions<CaretData>({
    containerRef: box,
  });
  return (
    <div
      ref={box}
      aria-hidden
      className="pointer-events-none absolute inset-0 z-10"
    >
      {cursors.map((c) => {
        const color =
          typeof c.data?.color === 'string' &&
          /^#[0-9a-f]{6}$/i.test(c.data.color)
            ? c.data.color
            : '#626f86';
        return (
          <Fragment key={c.clientId}>
            {c.selectionRects.map((r, i) => (
              <div
                key={i}
                className="absolute"
                style={{ ...r, backgroundColor: `${color}33` }}
              />
            ))}
            {c.caretPosition && (
              <div
                className="collaboration-carets__caret absolute"
                style={{ ...c.caretPosition, borderColor: color }}
              >
                <span
                  className="collaboration-carets__label"
                  style={{ backgroundColor: color }}
                  data-name={
                    typeof c.data?.name === 'string' ? c.data.name : ''
                  }
                  data-testid="collab-caret"
                />
              </div>
            )}
          </Fragment>
        );
      })}
    </div>
  );
}

/** The people editing this field right now, as small coloured avatars (like the carets). */
function Peers({
  peers,
  label,
}: {
  peers: Peer[];
  label: (names: string) => string;
}) {
  if (peers.length === 0) return null;
  const names = peers.map((p) => p.name).join(', ');
  const shown = peers.slice(0, 4);
  return (
    <output
      className="flex -space-x-1.5"
      aria-label={label(names)}
      title={label(names)}
      data-testid="collab-peers"
    >
      {shown.map((p) => (
        <span
          key={p.id}
          className="flex size-5 items-center justify-center rounded-full text-[0.6rem] font-semibold text-white ring-2 ring-surface"
          style={{ backgroundColor: p.color }}
          data-testid="collab-peer"
        >
          {initials(p.name)}
        </span>
      ))}
      {peers.length > shown.length && (
        <span className="flex size-5 items-center justify-center rounded-full bg-surface-tertiary text-[0.6rem] font-semibold ring-2 ring-surface">
          +{peers.length - shown.length}
        </span>
      )}
    </output>
  );
}
