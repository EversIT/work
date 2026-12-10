'use client';

import type { JSONContent } from '@tiptap/core';
import Collaboration from '@tiptap/extension-collaboration';
import CollaborationCaret from '@tiptap/extension-collaboration-caret';
import { EditorContent, useEditor, type Editor } from '@tiptap/react';
import { useTranslations } from 'next-intl';
import { useCallback, useEffect, useRef, useState } from 'react';
import { initials, type Peer } from '../../lib/presence';
import { isEmptyDoc, toDoc } from '../../lib/rich';
import { richExtensions } from './extensions';
import {
  CollabClient,
  FRAGMENT,
  cardEndpoints,
  type CollabStatus,
} from './collab-client';
import { RichView } from './rich-view';
import { editorClass, Toolbar } from './rich-editor';

const SAVE_AFTER_MS = 1500;

type Labels = Record<
  'live' | 'offline' | 'connecting' | 'saving' | 'saved',
  string
> & { alsoEditing: (names: string) => string };
type SaveState = 'idle' | 'saving' | 'saved';

/**
 * A rich-text field of a card that several people can edit at once. Edits travel through the
 * shared Yjs document; the document's JSON is also saved into the card (`onSave`) a moment after
 * the last local edit, so the card, its API and searches always have the current text.
 * People who may not edit see the saved content.
 */
export function CollabField({
  label,
  cardId,
  slug,
  value,
  canWrite,
  onSave,
}: {
  label: string;
  cardId: string;
  slug: string;
  value: unknown;
  canWrite: boolean;
  /** Saves the document into the card as the editor's own save (see `collab_keep`). */
  onSave: (doc: JSONContent | null) => Promise<void>;
}) {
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
    alsoEditing: (names) => t('alsoEditing', { names }),
  };
  return (
    <Session
      key={generation}
      label={label}
      cardId={cardId}
      slug={slug}
      value={value}
      onSave={onSave}
      onReset={reset}
      text={text}
    />
  );
}

function Session({
  label,
  cardId,
  slug,
  value,
  onSave,
  onReset,
  text,
}: {
  label: string;
  cardId: string;
  slug: string;
  value: unknown;
  onSave: (doc: JSONContent | null) => Promise<void>;
  onReset: () => void;
  text: Labels;
}) {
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
    const c = new CollabClient(
      cardEndpoints(cardId, slug),
      () => toDoc(valueRef.current),
      {
        onStatus: (s) => !cancelled && setStatus(s),
        onReset: () => !cancelled && onReset(),
        onLocalChange: () => !cancelled && setSaved('idle'),
        onPeers: (p) => !cancelled && setPeers(p),
      },
    );
    c.start().then(
      () => (cancelled ? c.stop() : setClient(c)),
      () => !cancelled && setStatus('offline'),
    );
    return () => {
      cancelled = true;
      c.stop();
    };
  }, [cardId, slug, onReset]);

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
      label={label}
      client={client}
      status={status}
      saved={saved}
      setSaved={setSaved}
      onSave={onSave}
      peers={peers}
      text={text}
    />
  );
}

function Editing({
  label,
  client,
  status,
  saved,
  setSaved,
  onSave,
  peers,
  text,
}: {
  label: string;
  client: CollabClient;
  status: CollabStatus;
  saved: SaveState;
  setSaved: (s: SaveState) => void;
  onSave: (doc: JSONContent | null) => Promise<void>;
  peers: Peer[];
  text: Labels;
}) {
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const editorRef = useRef<Editor | null>(null);
  // The parent re-renders often and passes a new function each time; saving must not restart.
  const onSaveRef = useRef(onSave);
  useEffect(() => {
    onSaveRef.current = onSave;
  });

  const saveRef = useRef<() => Promise<void>>(async () => undefined);
  useEffect(() => {
    saveRef.current = async () => {
      clearTimeout(timer.current);
      const editor = editorRef.current;
      if (!editor || editor.isDestroyed || !client.hasUnsavedEdits()) return;
      client.setUnsaved(false);
      setSaved('saving');
      try {
        await client.push(); // everything typed is on the server before the card is written
        const doc = editor.getJSON();
        await onSaveRef.current(isEmptyDoc(doc) ? null : doc);
        setSaved('saved');
      } catch {
        client.setUnsaved(true); // try again with the next edit or blur
        setSaved('idle');
      }
    };
  }, [client, setSaved]);

  const editor = useEditor(
    {
      extensions: [
        ...richExtensions(true),
        Collaboration.configure({ document: client.doc, field: FRAGMENT }),
        // Draws the others' carets and selections from the awareness. Their name and colour come
        // from the server; what we set as our own `user` is never sent.
        CollaborationCaret.configure({
          provider: { awareness: client.awareness },
          user: {},
          render: caret,
        }),
      ],
      immediatelyRender: false,
      editorProps: {
        attributes: {
          'aria-label': label,
          role: 'textbox',
          'aria-multiline': 'true',
        },
      },
      onCreate: ({ editor: e }) => {
        editorRef.current = e;
      },
      onUpdate: () => {
        if (!client.hasUnsavedEdits()) return; // a change that came from somebody else
        clearTimeout(timer.current);
        timer.current = setTimeout(() => void saveRef.current(), SAVE_AFTER_MS);
      },
      onBlur: () => void saveRef.current(),
    },
    [client],
  );

  // Leaving the page or the card must not lose the last edits.
  useEffect(() => {
    const flush = saveRef;
    return () => {
      if (client.hasUnsavedEdits()) void flush.current();
    };
  }, [client]);

  if (!editor)
    return (
      <div
        className="min-h-24 rounded-sm border border-field-border"
        aria-busy
      />
    );
  return (
    <div data-testid={`collab-${label}`}>
      <div className="mb-1 flex items-center justify-between">
        <p className="text-xs font-semibold text-muted">{label}</p>
        <div className="flex items-center gap-2">
          <Peers peers={peers} label={text.alsoEditing} />
          <p
            className="text-xs text-muted"
            aria-live="polite"
            data-testid="collab-status"
          >
            {status === 'live'
              ? text.live
              : status === 'offline'
                ? text.offline
                : text.connecting}
            {saved === 'saving'
              ? ` · ${text.saving}`
              : saved === 'saved'
                ? ` · ${text.saved}`
                : ''}
          </p>
        </div>
      </div>
      <div className="overflow-hidden rounded-sm border border-field-border bg-surface focus-within:border-accent">
        <Toolbar editor={editor} history={false} />
        {/* Room above the first line for the name tags of others' carets. */}
        <EditorContent editor={editor} className={`${editorClass} pt-5`} />
      </div>
    </div>
  );
}

/**
 * Another person's caret. The name is drawn by CSS from `data-name`, so it is not part of the
 * editor's text: it cannot be selected or copied and does not show up in the field's content.
 */
function caret(user: Record<string, unknown>): HTMLElement {
  const color =
    typeof user.color === 'string' && /^#[0-9a-f]{6}$/i.test(user.color)
      ? user.color
      : '#626f86';
  const el = document.createElement('span');
  el.className = 'collaboration-carets__caret';
  el.style.borderColor = color;
  el.setAttribute('aria-hidden', 'true');
  const label = document.createElement('span');
  label.className = 'collaboration-carets__label';
  label.style.backgroundColor = color;
  label.dataset.name = typeof user.name === 'string' ? user.name : '';
  label.dataset.testid = 'collab-caret';
  el.append(label);
  return el;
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
