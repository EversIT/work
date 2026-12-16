'use client';

import { Button, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import {
  ChevronLeft,
  ChevronRight,
  Download,
  FileText,
  Paperclip,
  Trash2,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useCallback, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { apiFetchBlob } from '../../api/blob';
import {
  addCardAttachment,
  getListCardAttachmentsQueryKey,
  removeCardAttachment,
  useListCardAttachments,
} from '../../api/generated/cards/cards';
import { uploadFile } from '../../api/generated/files/files';
import { useListCardActivities } from '../../api/generated/activities/activities';
import { body, errorKind, serverMessage } from '../../lib/api';
import { collectFiles, isText, type IssueFile } from '../../lib/issue-files';
import type { UploadImage } from '../editor/toolbar-buttons';
import { downloadFile } from './files';

/**
 * Stores a file for the issue: uploaded to the project and put on the issue's attachments, so it
 * shows there, whether it was dropped into the description or onto the attachments.
 */
export function useIssueUpload(
  cardId: string,
  projectId: string | undefined,
): UploadImage {
  const qc = useQueryClient();
  return useCallback(
    async (file: File) => {
      if (!projectId) return null;
      const stored = body(await uploadFile(projectId, { file }));
      if (!stored?.id) return null;
      await addCardAttachment(cardId, { file_id: stored.id });
      await qc.invalidateQueries({
        queryKey: getListCardAttachmentsQueryKey(cardId),
      });
      return { id: stored.id, name: stored.name };
    },
    [cardId, projectId, qc],
  );
}

/** Files dragged in from outside the page (not text or an issue being moved). */
export const hasFiles = (e: React.DragEvent) =>
  Array.from(e.dataTransfer?.types ?? []).includes('Files');

/**
 * The issue's attachments, under the description: its own files, and every image and file in the
 * description and the comments. Files can be dropped here or picked; a click opens the viewer.
 */
export function IssueAttachments({
  cardId,
  projectId,
  description,
  canWrite,
}: {
  cardId: string;
  projectId: string | undefined;
  description: unknown;
  canWrite: boolean;
}) {
  const t = useTranslations('issue');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const own = body(useListCardAttachments(cardId).data) ?? [];
  const acts = body(useListCardActivities(cardId).data) ?? [];
  const upload = useIssueUpload(cardId, projectId);
  const pick = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const files = collectFiles(own, description, acts);
  const ownIds = new Set(own.map((f) => f.id));

  const store = async (list: File[]) => {
    for (const file of list) {
      const pending = toast(t('uploading', { name: file.name }), {
        timeout: 0,
      });
      try {
        if (!(await upload(file))) throw new Error('upload failed');
      } catch (e) {
        toast.danger(serverMessage(e) ?? te(errorKind(e)));
      } finally {
        toast.close(pending);
      }
    }
  };
  const remove = async (id: string) => {
    try {
      await removeCardAttachment(cardId, id);
      await qc.invalidateQueries({
        queryKey: getListCardAttachmentsQueryKey(cardId),
      });
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    }
  };

  if (files.length === 0 && !canWrite) return null;
  return (
    <section aria-label={t('attachments')} data-testid="issue-attachments">
      <div
        className={`rounded-xl transition-colors ${over ? 'bg-accent/5 ring-2 ring-accent ring-dashed' : ''}`}
        onDragOver={(e) => {
          if (!canWrite || !hasFiles(e)) return;
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget as Node))
            setOver(false);
        }}
        onDrop={(e) => {
          if (!canWrite || !hasFiles(e)) return;
          e.preventDefault();
          e.stopPropagation();
          setOver(false);
          void store(Array.from(e.dataTransfer.files));
        }}
      >
        <div className="mb-2 flex items-center justify-between">
          <h3 className="text-base font-semibold">
            {t('attachments')}
            {files.length > 0 && (
              <span className="ml-2 text-sm font-normal text-muted">
                {files.length}
              </span>
            )}
          </h3>
          {canWrite && (
            <>
              <input
                ref={pick}
                type="file"
                multiple
                className="hidden"
                data-testid="attachment-input"
                onChange={(e) => {
                  const list = Array.from(e.target.files ?? []);
                  e.target.value = '';
                  void store(list);
                }}
              />
              <Button
                size="sm"
                variant="ghost"
                onPress={() => pick.current?.click()}
                data-testid="add-attachment"
              >
                <Paperclip size={14} />
                {t('attach')}
              </Button>
            </>
          )}
        </div>
        {files.length === 0 ? (
          <button
            type="button"
            onClick={() => pick.current?.click()}
            className="w-full rounded-xl border-2 border-dashed border-separator px-4 py-5 text-sm text-muted hover:border-accent/60"
          >
            {t('dropFiles')}
          </button>
        ) : (
          <ul className="flex flex-wrap gap-2" data-testid="attachment-list">
            {files.map((f, i) => (
              <li key={f.id} className="group relative">
                <button
                  type="button"
                  onClick={() => setOpen(i)}
                  title={f.name}
                  data-testid={`attachment-${f.name}`}
                  className="flex h-24 w-32 flex-col overflow-hidden rounded-lg border border-separator bg-surface text-left transition-shadow hover:shadow-md focus:outline-none focus-visible:ring-2 focus-visible:ring-accent"
                >
                  {f.image ? (
                    <Thumb id={f.id} name={f.name} />
                  ) : isText(f) ? (
                    <TextThumb id={f.id} />
                  ) : (
                    <span className="flex flex-1 items-center justify-center text-muted">
                      <FileText size={28} />
                    </span>
                  )}
                  <span className="truncate border-t border-separator px-2 py-1 text-xs">
                    {f.name}
                  </span>
                </button>
                {canWrite && ownIds.has(f.id) && (
                  <button
                    type="button"
                    aria-label={t('removeAttachment', { name: f.name })}
                    onClick={() => void remove(f.id)}
                    className="absolute top-1 right-1 rounded-md bg-surface/90 p-1 text-muted opacity-0 shadow-sm transition group-hover:opacity-100 hover:text-danger focus-visible:opacity-100"
                  >
                    <Trash2 size={12} />
                  </button>
                )}
              </li>
            ))}
          </ul>
        )}
        {open !== null && files[open] && (
          <FileViewer files={files} index={open} onIndex={setOpen} />
        )}
      </div>
    </section>
  );
}

/** A stored file's bytes, fetched with the bearer token and shown from memory. */
function useBlobUrl(id: string) {
  // Kept with the file it belongs to, so a new file shows nothing until its bytes are there.
  const [loaded, setLoaded] = useState<{ id: string; url: string } | null>(
    null,
  );
  useEffect(() => {
    let made: string | null = null;
    let gone = false;
    apiFetchBlob(`/api/v1/files/${id}`)
      .then((blob) => {
        if (gone) return;
        made = URL.createObjectURL(blob);
        setLoaded({ id, url: made });
      })
      .catch(() => {});
    return () => {
      gone = true;
      if (made) URL.revokeObjectURL(made);
    };
  }, [id]);
  return loaded?.id === id ? loaded.url : null;
}

const MIN_ZOOM = 1;
const MAX_ZOOM = 8;
const clampZoom = (z: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));

/**
 * A picture that can be looked at closely: the wheel, +/− or the buttons zoom, a double click
 * switches between fitting and 2.5×, and a zoomed picture is moved by dragging. 0 fits it again.
 */
function ZoomImage({
  src,
  alt,
  diagram,
}: {
  src: string;
  alt: string;
  diagram?: boolean;
}) {
  const t = useTranslations('issue');
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const drag = useRef<{ x: number; y: number; px: number; py: number } | null>(
    null,
  );
  const frame = useRef<HTMLDivElement>(null);
  const zoomTo = useCallback((z: number) => {
    const next = clampZoom(z);
    setZoom(next);
    if (next === 1) setPan({ x: 0, y: 0 });
  }, []);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === '+' || e.key === '=') zoomTo(zoom * 1.25);
      if (e.key === '-') zoomTo(zoom / 1.25);
      if (e.key === '0') zoomTo(1);
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [zoom, zoomTo]);
  // The wheel zooms (not scrolls the page behind): a native listener, as React's is passive.
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      setZoom((z) => {
        const next = clampZoom(z * (e.deltaY < 0 ? 1.15 : 1 / 1.15));
        if (next === 1) setPan({ x: 0, y: 0 });
        return next;
      });
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, []);
  return (
    <>
      <div
        ref={frame}
        className={`flex h-full w-full items-center justify-center overflow-hidden ${zoom > 1 ? 'cursor-grab active:cursor-grabbing' : 'cursor-zoom-in'}`}
        data-testid="viewer-image"
        onDoubleClick={() => zoomTo(zoom > 1 ? 1 : 2.5)}
        onPointerDown={(e) => {
          if (zoom <= 1) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { x: e.clientX, y: e.clientY, px: pan.x, py: pan.y };
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d) return;
          setPan({
            x: d.px + (e.clientX - d.x) / zoom,
            y: d.py + (e.clientY - d.y) / zoom,
          });
        }}
        onPointerUp={() => {
          drag.current = null;
        }}
      >
        {/* eslint-disable-next-line @next/next/no-img-element -- a blob URL, not something to optimise */}
        <img
          src={src}
          alt={alt}
          draggable={false}
          style={{
            transform: `scale(${zoom}) translate(${pan.x}px, ${pan.y}px)`,
          }}
          className={`max-h-full max-w-full rounded-md object-contain shadow-2xl transition-transform duration-75 select-none${diagram ? ' bg-white' : ''}`}
        />
      </div>
      <div className="absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-full bg-black/60 px-2 py-1 text-sm">
        <button
          type="button"
          onClick={() => zoomTo(zoom / 1.25)}
          disabled={zoom <= MIN_ZOOM}
          className="rounded-full p-1.5 hover:bg-white/10 disabled:opacity-40"
          aria-label={t('zoomOut')}
          data-testid="zoom-out"
        >
          <ZoomOut size={16} />
        </button>
        <button
          type="button"
          onClick={() => zoomTo(1)}
          className="min-w-14 rounded-full px-2 py-1 tabular-nums hover:bg-white/10"
          aria-label={t('zoomFit')}
          title={t('zoomFit')}
          data-testid="zoom-level"
        >
          {Math.round(zoom * 100)} %
        </button>
        <button
          type="button"
          onClick={() => zoomTo(zoom * 1.25)}
          disabled={zoom >= MAX_ZOOM}
          className="rounded-full p-1.5 hover:bg-white/10 disabled:opacity-40"
          aria-label={t('zoomIn')}
          data-testid="zoom-in"
        >
          <ZoomIn size={16} />
        </button>
      </div>
    </>
  );
}

/** Text files are shown up to this size; longer ones are cut, with a note. */
const TEXT_LIMIT = 200_000;

/** A text file's content (the start of it, for long files). */
function useBlobText(id: string) {
  const [loaded, setLoaded] = useState<{
    id: string;
    text: string;
    cut: boolean;
  } | null>(null);
  useEffect(() => {
    let gone = false;
    apiFetchBlob(`/api/v1/files/${id}`)
      .then(async (blob) => {
        const text = await blob.slice(0, TEXT_LIMIT).text();
        if (!gone) setLoaded({ id, text, cut: blob.size > TEXT_LIMIT });
      })
      .catch(() => {});
    return () => {
      gone = true;
    };
  }, [id]);
  return loaded?.id === id ? loaded : null;
}

function TextThumb({ id }: { id: string }) {
  const loaded = useBlobText(id);
  return (
    <pre className="min-h-0 flex-1 overflow-hidden bg-surface-secondary px-2 py-1.5 font-mono text-[9px] leading-tight whitespace-pre-wrap text-muted">
      {loaded ? loaded.text.slice(0, 400) : ''}
    </pre>
  );
}

function TextPreview({ id }: { id: string }) {
  const t = useTranslations('issue');
  const loaded = useBlobText(id);
  if (!loaded)
    return (
      <span className="size-10 animate-spin rounded-full border-2 border-white/30 border-t-white" />
    );
  return (
    <div className="flex h-full w-[min(64rem,100%)] flex-col overflow-hidden rounded-md bg-surface text-foreground shadow-2xl">
      <pre
        className="min-h-0 flex-1 overflow-auto p-4 font-mono text-sm leading-relaxed whitespace-pre-wrap"
        data-testid="viewer-text"
      >
        {loaded.text}
      </pre>
      {loaded.cut && (
        <p className="border-t border-separator px-4 py-2 text-xs text-muted">
          {t('textCut')}
        </p>
      )}
    </div>
  );
}

function Thumb({ id, name }: { id: string; name: string }) {
  const url = useBlobUrl(id);
  return url ? (
    // eslint-disable-next-line @next/next/no-img-element -- a blob URL, not something to optimise
    <img src={url} alt={name} className="min-h-0 flex-1 object-cover" />
  ) : (
    <span className="flex-1 animate-pulse bg-surface-secondary" aria-busy />
  );
}

/**
 * The attachments one at a time, over the page: the picture large, or the file to download;
 * arrows (and the arrow keys) go to the next and previous one, Escape closes.
 */
export function FileViewer({
  files,
  index,
  onIndex,
}: {
  files: IssueFile[];
  index: number;
  onIndex: (i: number | null) => void;
}) {
  const t = useTranslations('issue');
  const file = files[index];
  const url = useBlobUrl(file.id);
  const close = useRef<HTMLButtonElement>(null);
  const go = useCallback(
    (by: number) => onIndex((index + by + files.length) % files.length),
    [files.length, index, onIndex],
  );
  useEffect(() => {
    close.current?.focus();
  }, []);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      // Taken before the issue panel sees it: Escape closes the viewer, not the issue.
      if (['Escape', 'ArrowLeft', 'ArrowRight'].includes(e.key)) {
        e.stopPropagation();
        e.preventDefault();
      }
      if (e.key === 'Escape') onIndex(null);
      if (e.key === 'ArrowRight' && files.length > 1) go(1);
      if (e.key === 'ArrowLeft' && files.length > 1) go(-1);
    };
    window.addEventListener('keydown', key, true);
    return () => window.removeEventListener('keydown', key, true);
  }, [files.length, go, onIndex]);

  return createPortal(
    <dialog
      open
      aria-modal="true"
      aria-label={file.name}
      data-testid="file-viewer"
      className="fixed inset-0 z-[100] m-0 flex h-full max-h-none w-full max-w-none flex-col border-0 bg-black/85 p-0 text-white"
    >
      <header className="flex items-center gap-3 px-4 py-3">
        <span className="min-w-0 flex-1 truncate text-sm font-medium">
          {file.name}
        </span>
        {files.length > 1 && (
          <span className="text-sm text-white/70" data-testid="viewer-count">
            {index + 1} / {files.length}
          </span>
        )}
        <button
          type="button"
          onClick={() => void downloadFile(file.id, file.name)}
          className="rounded-md p-2 hover:bg-white/10"
          aria-label={t('download')}
          title={t('download')}
        >
          <Download size={18} />
        </button>
        <button
          ref={close}
          type="button"
          onClick={() => onIndex(null)}
          className="rounded-md p-2 hover:bg-white/10"
          aria-label={t('closeViewer')}
          data-testid="viewer-close"
        >
          <X size={18} />
        </button>
      </header>
      <div
        className="relative flex min-h-0 flex-1 items-center justify-center px-16 pb-8"
        onClick={(e) => e.target === e.currentTarget && onIndex(null)}
        role="presentation"
      >
        {files.length > 1 && (
          <button
            type="button"
            onClick={() => go(-1)}
            className="absolute left-3 rounded-full bg-white/10 p-3 hover:bg-white/20"
            aria-label={t('previousFile')}
            data-testid="viewer-prev"
          >
            <ChevronLeft size={22} />
          </button>
        )}
        {file.image ? (
          url ? (
            <ZoomImage
              key={file.id}
              src={url}
              alt={file.name}
              diagram={file.diagram}
            />
          ) : (
            <span className="size-10 animate-spin rounded-full border-2 border-white/30 border-t-white" />
          )
        ) : isText(file) ? (
          <TextPreview id={file.id} />
        ) : file.type === 'application/pdf' && url ? (
          <iframe
            src={url}
            title={file.name}
            className="h-full w-full max-w-4xl rounded-md bg-white"
          />
        ) : (
          <div className="flex flex-col items-center gap-4 text-center">
            <FileText size={64} className="text-white/70" />
            <p className="text-sm text-white/80">{t('noPreview')}</p>
            <Button onPress={() => void downloadFile(file.id, file.name)}>
              <Download size={14} />
              {t('download')}
            </Button>
          </div>
        )}
        {files.length > 1 && (
          <button
            type="button"
            onClick={() => go(1)}
            className="absolute right-3 rounded-full bg-white/10 p-3 hover:bg-white/20"
            aria-label={t('nextFile')}
            data-testid="viewer-next"
          >
            <ChevronRight size={22} />
          </button>
        )}
      </div>
    </dialog>,
    document.body,
  );
}
