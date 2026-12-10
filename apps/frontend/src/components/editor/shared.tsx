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
import { useEffect, useState, type ElementType } from 'react';
import { apiFetchBlob } from '../../api/blob';
import { isDemo } from '../../demo';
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
  { icon: ElementType; className: string }
> = {
  info: { icon: Info, className: 'bg-accent-soft [&>svg]:text-accent' },
  note: {
    icon: StickyNote,
    className: 'bg-surface-secondary [&>svg]:text-muted',
  },
  tip: { icon: Lightbulb, className: 'bg-success-soft [&>svg]:text-success' },
  success: {
    icon: CircleCheck,
    className: 'bg-success-soft [&>svg]:text-success',
  },
  warning: {
    icon: TriangleAlert,
    className: 'bg-warning-soft [&>svg]:text-warning',
  },
  error: { icon: CircleAlert, className: 'bg-danger-soft [&>svg]:text-danger' },
};

export function calloutVariant(v: unknown): CalloutVariant {
  return CALLOUT_VARIANTS.includes(v as CalloutVariant)
    ? (v as CalloutVariant)
    : 'info';
}

/** The frame of a callout; its content goes after the icon. */
export const calloutClass = 'my-1 flex gap-2.5 rounded-md p-3';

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

/** A stored image: files need the bearer token, so the bytes are fetched and shown from memory. */
export function FileImage({
  fileId: id,
  alt: altValue,
  width: widthValue,
  align,
}: {
  fileId: unknown;
  alt?: unknown;
  width?: unknown;
  align?: unknown;
}) {
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const fileId = isUuid(id) ? id : null;
  useEffect(() => {
    if (!fileId || isDemo()) return;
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
  return src ? (
    <div className={alignClass}>
      {/* eslint-disable-next-line @next/next/no-img-element -- a blob URL, not something to optimise */}
      <img
        src={src}
        alt={alt}
        width={Number.isInteger(width) && width > 0 ? width : undefined}
        className="rich-image inline-block h-auto max-w-full rounded-md align-top"
      />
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
