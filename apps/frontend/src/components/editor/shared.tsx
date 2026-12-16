'use client';

// Pieces drawn the same way in the editor and in the read-only view. Nothing here imports Plate,
// so the read-only view (on every board) stays free of editor code.

import {
  CircleAlert,
  CircleCheck,
  Info,
  Lightbulb,
  StickyNote,
  TriangleAlert,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  createContext,
  useContext,
  useEffect,
  useState,
  type ElementType,
  type ReactNode,
  type Ref,
} from 'react';
import { apiFetchBlob } from '../../api/blob';
import {
  PANEL_KINDS,
  STATUS_COLORS,
  isUuid,
  type PanelKind,
  type StatusColor,
} from '../../lib/rich';

/** The six kinds of callout. Each has a fixed icon and colour; a callout only stores its kind. */
export const CALLOUT_VARIANTS = PANEL_KINDS;
export type CalloutVariant = PanelKind;

export const calloutStyle: Record<
  CalloutVariant,
  { icon: ElementType; className: string; iconClass: string }
> = {
  info: {
    icon: Info,
    className: 'border-(--brand) bg-(--brand-soft) [&>svg]:text-(--brand)',
    iconClass: 'text-(--brand)',
  },
  note: {
    icon: StickyNote,
    className: 'border-muted/50 bg-surface-secondary [&>svg]:text-muted',
    iconClass: 'text-muted',
  },
  tip: {
    icon: Lightbulb,
    className: 'border-success bg-success-soft [&>svg]:text-success',
    iconClass: 'text-success',
  },
  success: {
    icon: CircleCheck,
    className: 'border-success bg-success-soft [&>svg]:text-success',
    iconClass: 'text-success',
  },
  warning: {
    icon: TriangleAlert,
    className: 'border-warning bg-warning-soft [&>svg]:text-warning',
    iconClass: 'text-warning',
  },
  error: {
    icon: CircleAlert,
    className: 'border-danger bg-danger-soft [&>svg]:text-danger',
    iconClass: 'text-danger',
  },
};

export function calloutVariant(v: unknown): CalloutVariant {
  return CALLOUT_VARIANTS.includes(v as CalloutVariant)
    ? (v as CalloutVariant)
    : 'info';
}

/** The frame of a callout; its content goes after the icon. */
export const calloutClass =
  'my-1.5 flex gap-3 rounded-lg border-l-[3px] py-3 pr-4 pl-3.5';

export const STATUS_CLASS: Record<StatusColor, string> = {
  neutral: 'bg-surface-tertiary text-foreground',
  purple: 'bg-accent-soft text-accent',
  blue: 'bg-accent-soft text-accent',
  red: 'bg-danger-soft text-danger',
  yellow: 'bg-warning-soft text-warning',
  green: 'bg-success-soft text-success',
};

/** A status lozenge, as Jira draws them. */
export function StatusPill({
  label,
  color,
}: {
  label: unknown;
  color: unknown;
}) {
  const c: StatusColor = STATUS_COLORS.includes(color as StatusColor)
    ? (color as StatusColor)
    : 'neutral';
  return (
    <span
      className={`rounded px-1 text-[0.8em] font-semibold uppercase ${STATUS_CLASS[c]}`}
    >
      {typeof label === 'string' ? label : ''}
    </span>
  );
}

/** Where pictures can be opened large (a read view): provide what a click on one does. */
export const ImageOpenContext = createContext<
  ((fileId: string) => void) | null
>(null);

/** A stored image: files need the bearer token, so the bytes are fetched and shown from memory. */
export function FileImage({
  fileId: id,
  alt: altValue,
  width: widthValue,
  align,
  diagram = false,
  frameRef,
  children,
}: {
  fileId: unknown;
  alt?: unknown;
  width?: unknown;
  align?: unknown;
  /** A draw.io diagram: drawn in the colours of the theme (see `.rich-diagram`). */
  diagram?: boolean;
  /** The box around the image itself, to measure it (resizing in the editor). */
  frameRef?: Ref<HTMLSpanElement>;
  /** Drawn over the image, in its box: the editor's handles and size buttons. */
  children?: ReactNode;
}) {
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const open = useContext(ImageOpenContext);
  const t = useTranslations('rich');
  const fileId = isUuid(id) ? id : null;
  useEffect(() => {
    if (!fileId) return;
    let url: string | null = null;
    let gone = false;
    apiFetchBlob(`/api/v1/files/${fileId}`)
      .then((blob) => {
        if (gone) return;
        url = URL.createObjectURL(blob);
        setSrc(url);
      })
      .catch(() => !gone && setFailed(true));
    return () => {
      gone = true;
      if (url) URL.revokeObjectURL(url);
    };
  }, [fileId]);
  const alt = typeof altValue === 'string' ? altValue : '';
  const width = Number(widthValue);
  const sized = Number.isInteger(width) && width > 0;
  // The image keeps its own size (up to the width of the text); a block around it does the
  // alignment, so a container that stretches its children cannot blow a small image up.
  const alignClass =
    align === 'center' ? 'text-center' : align === 'right' ? 'text-right' : '';
  if (!fileId || failed)
    return (
      <p className="rounded-md border border-dashed border-separator px-3 py-2 text-xs text-muted">
        {alt || 'image'}
      </p>
    );
  const picture = (
    // eslint-disable-next-line @next/next/no-img-element -- a blob URL, not something to optimise
    <img
      src={src ?? undefined}
      alt={alt}
      width={sized ? width : undefined}
      // Without a size of its own an image stays within the screen: a tall screenshot
      // would otherwise be the whole page.
      className={`rich-image inline-block h-auto max-w-full rounded-md align-top${sized ? '' : ' max-h-[70vh] w-auto'}${diagram ? ' rich-diagram' : ''}`}
    />
  );
  return src ? (
    <div className={alignClass}>
      <span
        ref={frameRef}
        className="relative inline-block max-w-full align-top"
      >
        {open ? (
          <button
            type="button"
            onClick={() => open(fileId)}
            aria-label={t('openImage', { name: alt || 'image' })}
            className="inline-block max-w-full cursor-zoom-in align-top"
            data-testid="rich-image-open"
          >
            {picture}
          </button>
        ) : (
          picture
        )}
        {children}
      </span>
    </div>
  ) : (
    <div
      className="h-24 animate-pulse rounded-md bg-surface-secondary"
      aria-busy
    />
  );
}

/** Content imported from Confluence that has no counterpart here. */
export function LegacyMacro({ name }: { name: unknown }) {
  const t = useTranslations('rich');
  return (
    <div
      className="rounded-md border border-dashed border-separator px-3 py-2 text-xs text-muted"
      data-testid="rich-legacy-macro"
    >
      {t('legacyMacro', { name: typeof name === 'string' ? name : '?' })}
    </div>
  );
}
