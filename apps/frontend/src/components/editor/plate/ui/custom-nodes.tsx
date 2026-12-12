'use client';

import * as React from 'react';

import type { PlateElementProps } from 'platejs/react';

import {
  AlignCenterIcon,
  AlignLeftIcon,
  AlignRightIcon,
  PencilIcon,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  PlateElement,
  useEditorRef,
  useReadOnly,
  useSelected,
} from 'platejs/react';

import { useMedia } from '@/components/editor/media';

import { cn } from '@/components/editor/plate/lib/utils';
import { FileImage, LegacyMacro, StatusPill } from '@/components/editor/shared';
import { PropertiesReport } from '@/components/wiki/properties-report';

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
            className="absolute top-2 right-2 z-10 flex items-center gap-1.5 rounded-lg border border-border bg-surface/95 px-2.5 py-1 text-xs font-medium opacity-0 shadow-sm transition group-hover/img:opacity-100 focus-visible:opacity-100"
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
    'rounded-md px-2 py-1 text-xs font-medium hover:bg-surface-secondary';
  return (
    <div
      className="mt-1 flex w-fit flex-wrap items-center gap-0.5 rounded-lg border border-border bg-surface p-0.5 shadow-sm"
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

/** A status lozenge (from Confluence or Jira), kept as it was imported. */
export function StatusElement(props: PlateElementProps) {
  return (
    <PlateElement
      {...props}
      as="span"
      className="inline-block align-baseline"
      attributes={{ ...props.attributes, contentEditable: false }}
    >
      <StatusPill label={props.element.label} color={props.element.color} />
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
            className="h-7 w-40 rounded border border-separator bg-transparent px-2 text-sm text-foreground"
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
