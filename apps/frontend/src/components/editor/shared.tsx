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
  type MouseEvent,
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
    className: 'bg-(--brand-soft) [&>svg]:text-(--brand)',
    iconClass: 'text-(--brand)',
  },
  note: {
    icon: StickyNote,
    className:
      'bg-[color-mix(in_oklab,#8270db_16%,transparent)] [&>svg]:text-[#8270db]',
    iconClass: 'text-[#8270db]',
  },
  tip: {
    icon: Lightbulb,
    className:
      'bg-[color-mix(in_oklab,#1f9db0_15%,transparent)] [&>svg]:text-[#1f9db0]',
    iconClass: 'text-[#1f9db0]',
  },
  success: {
    icon: CircleCheck,
    className: 'bg-success-soft [&>svg]:text-success',
    iconClass: 'text-success',
  },
  warning: {
    icon: TriangleAlert,
    className: 'bg-warning-soft [&>svg]:text-warning',
    iconClass: 'text-warning',
  },
  error: {
    icon: CircleAlert,
    className: 'bg-danger-soft [&>svg]:text-danger',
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
  'my-2 flex gap-3 rounded-[4px] p-4 [&>svg]:size-5 [&>svg]:mt-0.5';

export const STATUS_CLASS: Record<StatusColor, string> = {
  neutral: 'bg-surface-tertiary text-foreground',
  purple: 'bg-accent-soft text-accent',
  blue: 'bg-accent-soft text-accent',
  red: 'bg-danger-soft text-danger',
  yellow: 'bg-warning-soft text-warning',
  green: 'bg-success-soft text-success',
};

/** A status lozenge. */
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

/** The headings of the text a contents block sits in, where the read view has no editor to ask. */
export const HeadingsContext = createContext<
  { level: number; text: string }[] | null
>(null);

/** A table of contents: the headings of the text, each jumping to its place. */
export function TocList({
  items,
  label,
}: {
  items: { level: number; text: string }[];
  label: string;
}) {
  const top = Math.min(...items.map((h) => h.level));
  const jump = (e: MouseEvent<HTMLElement>, i: number) => {
    const root = e.currentTarget.closest('.rich-prose, [data-slate-editor]');
    // The heading with this text (the n-th, when several read alike): finding it by its words
    // keeps it right whatever else sits in the text (columns, callouts, tables).
    const text = items[i].text;
    const nth = items.slice(0, i).filter((h) => h.text === text).length;
    Array.from(
      root?.querySelectorAll<HTMLElement>('h1, h2, h3, h4, h5, h6') ?? [],
    )
      .filter(
        (el) => el.textContent?.trim() === text && !el.closest('[data-toc]'),
      )
      [nth]?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  };
  return (
    <nav
      aria-label={label}
      data-toc
      className="my-3 rounded-lg border border-separator bg-surface-secondary px-4 py-3 text-sm"
      data-testid="toc"
    >
      <p className="pb-1.5 text-xs font-semibold uppercase tracking-wider text-muted">
        {label}
      </p>
      <ul className="flex flex-col">
        {items.map((h, i) => (
          <li key={i} style={{ paddingLeft: Math.min(h.level - top, 4) * 16 }}>
            <button
              type="button"
              onClick={(e) => jump(e, i)}
              className="py-0.5 text-left text-accent hover:underline"
            >
              {h.text}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
