'use client';

import { FileCard } from '@/components/rich/file-card';
import { IssueEmbed, ISSUE_KEY } from '@/components/rich/issue-embed';
import * as React from 'react';

import type { PlateElementProps } from 'platejs/react';

import {
  AlignCenterIcon,
  AlignLeftIcon,
  AlignRightIcon,
  PencilIcon,
} from 'lucide-react';
import { Popover } from '@heroui/react';
import { useTranslations } from 'next-intl';
import {
  PlateElement,
  useEditorRef,
  useEditorSelector,
  useReadOnly,
  useSelected,
} from 'platejs/react';

import { useMedia } from '@/components/editor/media';

import { cn } from '@/components/editor/plate/lib/utils';
import {
  FileImage,
  HeadingsContext,
  LegacyMacro,
  STATUS_CLASS,
  StatusPill,
  TocList,
} from '@/components/editor/shared';
import { headings } from '@/lib/wiki';
import { columnShare } from '@/components/rich/rich-view';
import { ChildPages } from '@/components/wiki/child-pages';
import { STATUS_COLORS, type StatusColor } from '@/lib/rich';
import {
  PropertiesReport,
  useWikiSpace,
} from '@/components/wiki/properties-report';

/** An attached file (`file{fileId}`), as the same card the read-only view shows. */
export function FileElement(props: PlateElementProps) {
  const { element } = props;
  const selected = useSelected();
  return (
    <PlateElement {...props}>
      <div
        contentEditable={false}
        className={cn(
          'w-fit min-w-72 rounded-xl',
          selected && 'ring-2 ring-pl-ring',
        )}
      >
        <FileCard
          fileId={element.fileId}
          name={element.name}
          contentType={element.contentType}
          bytes={element.size}
        />
      </div>
      {props.children}
    </PlateElement>
  );
}

/** An uploaded image (`img{fileId}`), loaded through the files API like in the read-only view. */
export function ImageElement(props: PlateElementProps) {
  const { element } = props;
  const selected = useSelected();
  const readOnly = useReadOnly();
  const media = useMedia();
  const editor = useEditorRef();
  const resize = useImageResize(element);
  const t = useTranslations('editor');
  // A draw.io diagram opens again in draw.io: double click, or the button on it.
  const editable =
    element.diagram === true &&
    media.diagrams &&
    !readOnly &&
    typeof element.fileId === 'string';
  const edit = () =>
    media.openDiagram({
      id: element.id as string | undefined,
      fileId: element.fileId as string,
    });
  return (
    <PlateElement {...props} className="my-2">
      <div
        contentEditable={false}
        className={cn(
          'group/img relative rounded-md',
          selected && 'ring-2 ring-pl-ring ring-offset-2',
          editable && 'cursor-pointer',
        )}
        onDoubleClick={editable ? edit : undefined}
        data-testid={element.diagram ? 'rich-diagram-block' : undefined}
      >
        {editable && (
          <button
            type="button"
            onClick={edit}
            className="absolute top-2 right-2 z-10 flex items-center gap-1.5 rounded-full bg-overlay px-3 py-1 text-xs font-medium opacity-0 shadow-sm transition group-hover/img:opacity-100 focus-visible:opacity-100"
            data-testid="rich-diagram-edit"
          >
            <PencilIcon className="size-3.5" />
            {t('editDiagram')}
          </button>
        )}
        <FileImage
          fileId={element.fileId}
          alt={element.alt}
          width={resize.width ?? element.width}
          align={element.align}
          diagram={element.diagram === true}
          frameRef={resize.frame}
        >
          {!readOnly && (
            <>
              <ResizeHandle side="left" onPointerDown={resize.start} />
              <ResizeHandle side="right" onPointerDown={resize.start} />
            </>
          )}
        </FileImage>
        {!readOnly && selected && (
          <ImageSizeBar
            align={element.align}
            onWidth={resize.setFraction}
            onAlign={(align) =>
              editor.tf.setNodes(
                { align: align === 'left' ? undefined : align },
                { at: editor.api.findPath(element) },
              )
            }
          />
        )}
      </div>
      {props.children}
    </PlateElement>
  );
}

/** Smallest width an image can be dragged to, in pixels. */
const MIN_WIDTH = 48;

/**
 * Resizing an image: dragging a handle at its side, or a share of the text width. The width is
 * the element's `width` in pixels; none at all is the image's own size (up to the text width).
 */
function useImageResize(element: PlateElementProps['element']) {
  const editor = useEditorRef();
  const frame = React.useRef<HTMLSpanElement>(null);
  // The width while dragging, so the image follows the pointer without a change per pixel.
  const [width, setWidth] = React.useState<number | null>(null);
  const textWidth = () =>
    frame.current?.parentElement?.clientWidth ?? Number.POSITIVE_INFINITY;
  const save = (w: number | undefined) => {
    const at = editor.api.findPath(element);
    if (!at) return;
    if (w === undefined) editor.tf.unsetNodes('width', { at });
    else editor.tf.setNodes({ width: w }, { at });
  };
  const start = (e: React.PointerEvent<HTMLElement>) => {
    const box = frame.current?.getBoundingClientRect();
    if (!box) return;
    e.preventDefault();
    e.stopPropagation();
    const handle = e.currentTarget;
    handle.setPointerCapture(e.pointerId);
    const side = handle.dataset.side === 'left' ? -1 : 1;
    // A centred image grows on both sides: twice the pointer's way.
    const factor = element.align === 'center' ? 2 : 1;
    const from = e.clientX;
    const max = textWidth();
    let next = Math.round(box.width);
    const move = (ev: PointerEvent) => {
      next = Math.round(
        Math.min(
          max,
          Math.max(MIN_WIDTH, box.width + (ev.clientX - from) * side * factor),
        ),
      );
      setWidth(next);
    };
    const end = () => {
      handle.removeEventListener('pointermove', move);
      handle.removeEventListener('pointerup', end);
      handle.removeEventListener('pointercancel', end);
      save(next);
      setWidth(null);
    };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('pointerup', end);
    handle.addEventListener('pointercancel', end);
  };
  const setFraction = (fraction: number | null) => {
    if (fraction === null) return save(undefined);
    const max = textWidth();
    if (Number.isFinite(max))
      save(Math.max(MIN_WIDTH, Math.round(max * fraction)));
  };
  return { frame, width, start, setFraction };
}

function ResizeHandle({
  side,
  onPointerDown,
}: {
  side: 'left' | 'right';
  onPointerDown: (e: React.PointerEvent<HTMLElement>) => void;
}) {
  const t = useTranslations('editor');
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-label={t('imageResize')}
      data-side={side}
      data-testid={`image-resize-${side}`}
      onPointerDown={onPointerDown}
      className={cn(
        'absolute top-1/2 z-10 flex h-12 max-h-[80%] w-3 -translate-y-1/2 cursor-ew-resize touch-none items-center justify-center opacity-0 transition group-hover/img:opacity-100',
        side === 'left' ? 'left-1' : 'right-1',
      )}
    >
      <span className="h-full w-1.5 rounded-full border border-white/70 bg-black/50 shadow" />
    </button>
  );
}

/** Quick sizes and alignment of the selected image. */
function ImageSizeBar({
  align,
  onWidth,
  onAlign,
}: {
  align: unknown;
  onWidth: (fraction: number | null) => void;
  onAlign: (align: 'left' | 'center' | 'right') => void;
}) {
  const t = useTranslations('editor');
  const current = align === 'center' || align === 'right' ? align : 'left';
  const button =
    'rounded-full px-2.5 py-1 text-xs font-medium hover:bg-surface-secondary';
  return (
    <div
      className="mt-1 flex w-fit flex-wrap items-center gap-0.5 rounded-full bg-overlay p-0.5 shadow-(--overlay-shadow)"
      role="toolbar"
      tabIndex={-1}
      aria-label={t('imageSize')}
      data-testid="image-size-bar"
      onMouseDown={(e) => e.preventDefault()}
    >
      {(
        [
          ['imageSmall', 0.25],
          ['imageMedium', 0.5],
          ['imageFull', 1],
          ['imageOriginal', null],
        ] as const
      ).map(([key, fraction]) => (
        <button
          key={key}
          type="button"
          className={button}
          data-testid={`image-size-${key}`}
          onClick={() => onWidth(fraction)}
        >
          {t(key)}
        </button>
      ))}
      <span className="mx-1 h-4 w-px bg-border" />
      {(
        [
          ['left', AlignLeftIcon],
          ['center', AlignCenterIcon],
          ['right', AlignRightIcon],
        ] as const
      ).map(([value, Icon]) => (
        <button
          key={value}
          type="button"
          aria-label={t(`imageAlign.${value}`)}
          aria-pressed={current === value}
          className={cn(button, current === value && 'bg-surface-secondary')}
          onClick={() => onAlign(value)}
        >
          <Icon className="size-3.5" />
        </button>
      ))}
    </div>
  );
}

/**
 * A status lozenge. While writing, a click opens a small card to change its text and colour.
 */
export function StatusElement(props: PlateElementProps) {
  const { element } = props;
  const editor = useEditorRef();
  const readOnly = useReadOnly();
  const t = useTranslations('editor.status');
  const label = typeof element.label === 'string' ? element.label : '';
  const color = STATUS_COLORS.includes(element.color as StatusColor)
    ? (element.color as StatusColor)
    : 'neutral';
  const set = (props: { label?: string; color?: StatusColor }) =>
    editor.tf.setNodes(props, { at: editor.api.findPath(element) });
  return (
    <PlateElement
      {...props}
      as="span"
      className="inline-block align-baseline"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      {readOnly ? (
        <StatusPill label={label} color={color} />
      ) : (
        <Popover>
          <Popover.Trigger>
            <button
              type="button"
              className="cursor-pointer"
              aria-label={t('edit')}
              data-testid="status-lozenge"
            >
              <StatusPill label={label || t('placeholder')} color={color} />
            </button>
          </Popover.Trigger>
          <Popover.Content placement="bottom start">
            <Popover.Dialog>
              <div className="flex w-56 flex-col gap-2.5 p-3 text-sm">
                <input
                  value={label}
                  maxLength={100}
                  placeholder={t('placeholder')}
                  aria-label={t('text')}
                  onChange={(e) => set({ label: e.target.value })}
                  className="h-8 rounded-field border border-separator bg-transparent px-2"
                  data-testid="status-text"
                />
                <div className="flex gap-1.5">
                  {STATUS_COLORS.map((c) => (
                    <button
                      key={c}
                      type="button"
                      aria-pressed={c === color}
                      aria-label={t(`colors.${c}`)}
                      onClick={() => set({ color: c })}
                      className={cn(
                        'size-6 rounded',
                        STATUS_CLASS[c],
                        c === color && 'ring-2 ring-accent ring-offset-1',
                      )}
                    />
                  ))}
                </div>
              </div>
            </Popover.Dialog>
          </Popover.Content>
        </Popover>
      )}
      {props.children}
    </PlateElement>
  );
}

/** A table of contents of the text it is in, kept up to date while writing. */
export function TocElement(props: PlateElementProps) {
  const t = useTranslations('editor');
  const items = useEditorSelector((e) => headings(e.children), []);
  return (
    <PlateElement
      {...props}
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      {items.length ? (
        <HeadingsContext.Provider value={items}>
          <TocList items={items} label={t('toc')} />
        </HeadingsContext.Provider>
      ) : (
        <p className="my-3 rounded-2xl border border-dashed border-separator px-4 py-3 text-sm text-muted">
          {t('tocEmpty')}
        </p>
      )}
      {props.children}
    </PlateElement>
  );
}

/** Imported content without a counterpart here: shown as a box, kept as stored. */
export function LegacyMacroElement(props: PlateElementProps) {
  return (
    <PlateElement
      {...props}
      className="my-2"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      <LegacyMacro name={props.element.name} />
      {props.children}
    </PlateElement>
  );
}

/**
 * A page properties report in the text. Until it has a label it asks for one; afterwards it shows
 * the live table, and the label can be changed in place.
 */
/** An issue card in the text; empty, it asks for the key. */
export function IssueEmbedElement(props: PlateElementProps) {
  const { element } = props;
  const editor = useEditorRef();
  const readOnly = useReadOnly();
  const t = useTranslations('wiki');
  const key = typeof element.issueKey === 'string' ? element.issueKey : '';
  const [draft, setDraft] = React.useState(key);
  const [editing, setEditing] = React.useState(!key);
  const save = () => {
    const next = draft.trim().toUpperCase();
    if (!ISSUE_KEY.test(next)) return;
    editor.tf.setNodes(
      { issueKey: next },
      { at: editor.api.findPath(element) },
    );
    setEditing(false);
  };
  return (
    <PlateElement
      {...props}
      className="my-2"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      {!readOnly && editing ? (
        <form
          className="flex items-center gap-2 text-xs text-muted"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <label htmlFor={`issue-${element.id ?? 'key'}`}>
            {t('issueKey')}
          </label>
          <input
            id={`issue-${element.id ?? 'key'}`}
            ref={(el) => {
              if (el && !key) el.focus();
            }}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={() => (key ? setEditing(false) : save())}
            placeholder="ACME-12"
            className="h-7 w-40 rounded-field border border-separator bg-transparent px-2 text-sm text-foreground"
            data-testid="issue-embed-key"
          />
        </form>
      ) : (
        <div
          onDoubleClick={() => !readOnly && setEditing(true)}
          title={readOnly ? undefined : t('issueEdit')}
        >
          {key && <IssueEmbed issueKey={key} link={false} />}
        </div>
      )}
      {props.children}
    </PlateElement>
  );
}

export function PropertiesReportElement(props: PlateElementProps) {
  const { element } = props;
  const editor = useEditorRef();
  const readOnly = useReadOnly();
  const t = useTranslations('wiki.report');
  const label = typeof element.label === 'string' ? element.label : '';
  const [draft, setDraft] = React.useState(label);
  const save = () => {
    const next = draft.trim().toLowerCase();
    if (!/^[a-z0-9][a-z0-9_-]{0,49}$/.test(next)) return;
    editor.tf.setNodes({ label: next }, { at: editor.api.findPath(element) });
  };
  return (
    <PlateElement
      {...props}
      className="my-2"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      {!readOnly && (
        <form
          className="flex items-center gap-2 text-xs text-muted"
          onSubmit={(e) => {
            e.preventDefault();
            save();
          }}
        >
          <label htmlFor={`report-${element.id ?? 'label'}`}>
            {t('label')}
          </label>
          <input
            id={`report-${element.id ?? 'label'}`}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onBlur={save}
            placeholder={t('labelPlaceholder')}
            className="h-7 w-40 rounded-field border border-separator bg-transparent px-2 text-sm text-foreground"
            data-testid="properties-report-label"
          />
        </form>
      )}
      {label ? (
        <PropertiesReport
          label={label}
          columns={
            Array.isArray(element.columns)
              ? (element.columns as string[])
              : null
          }
        />
      ) : (
        <p className="py-2 text-sm text-muted">{t('needsLabel')}</p>
      )}
      {props.children}
    </PlateElement>
  );
}

/** Columns side by side (on a narrow screen, one below the other). */
export function ColumnGroupElement(props: PlateElementProps) {
  return (
    <PlateElement
      {...props}
      className="my-2 flex w-full gap-6 rounded-lg ring-1 ring-separator/60 ring-offset-4 ring-offset-transparent max-md:flex-col"
      data-testid="column-group"
    >
      {props.children}
    </PlateElement>
  );
}

/** One column: its width is a share of the row, in percent. */
export function ColumnElement(props: PlateElementProps) {
  return (
    <PlateElement
      {...props}
      className="min-w-0 rounded-md px-1"
      style={{ flex: `${columnShare(props.element.width)} 1 0` }}
    >
      {props.children}
    </PlateElement>
  );
}

/** The pages below this page, as a list. */
export function ChildPagesElement(props: PlateElementProps) {
  const t = useTranslations('wiki.children');
  const space = useWikiSpace();
  return (
    <PlateElement
      {...props}
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      {space?.pageId ? (
        <ChildPages />
      ) : (
        <p className="my-3 rounded-2xl border border-dashed border-separator px-4 py-3 text-sm text-muted">
          {t('needsPage')}
        </p>
      )}
      {props.children}
    </PlateElement>
  );
}
