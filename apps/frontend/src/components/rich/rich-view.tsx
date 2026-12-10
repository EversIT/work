'use client';

import type { JSONContent } from '@tiptap/core';
import { useTranslations } from 'next-intl';
import { useEffect, useState, type ReactNode } from 'react';
import { apiFetchBlob } from '../../api/blob';
import { isDemo } from '../../demo';
import {
  PANEL_KINDS,
  STATUS_COLORS,
  isIsoDate,
  isUuid,
  safeHref,
  toDoc,
  toHexColor,
  type PanelKind,
  type StatusColor,
} from '../../lib/rich';

/**
 * Draws a stored document with React elements. No HTML string is ever built or injected, so a
 * document cannot carry markup or script, whatever it contains; links are limited to http(s) and
 * mailto and always get `rel="noopener noreferrer nofollow"`.
 */
export function RichView({
  value,
  className,
}: {
  value: unknown;
  className?: string;
}) {
  const doc = toDoc(value);
  return (
    <div
      className={className ?? 'flex flex-col gap-2 break-words text-sm'}
      data-testid="rich-view"
    >
      {renderNodes(doc.content ?? [])}
    </div>
  );
}

function renderNodes(nodes: JSONContent[]): ReactNode {
  return nodes.map((n, i) => <Node key={i} node={n} />);
}

function Node({ node }: { node: JSONContent }): ReactNode {
  const kids = renderNodes(node.content ?? []);
  switch (node.type) {
    case 'paragraph':
      return <p className="min-h-[1.25em] whitespace-pre-wrap">{kids}</p>;
    case 'heading': {
      const level = Math.min(6, Math.max(1, Number(node.attrs?.level) || 1));
      const cls = HEADING_CLASS[level - 1];
      // One level below the page's own title, so the outline of the page stays right.
      const Tag = (['h2', 'h3', 'h4', 'h5', 'h6', 'h6'] as const)[level - 1];
      return <Tag className={cls}>{kids}</Tag>;
    }
    case 'bulletList':
      return <ul className="list-disc pl-6">{kids}</ul>;
    case 'orderedList':
      return (
        <ol
          className="list-decimal pl-6"
          start={Number(node.attrs?.start) || 1}
        >
          {kids}
        </ol>
      );
    case 'listItem':
      return <li>{kids}</li>;
    case 'blockquote':
      return (
        <blockquote className="border-l-4 border-border pl-3 text-muted">
          {kids}
        </blockquote>
      );
    case 'codeBlock':
      return (
        <figure className="overflow-hidden rounded-md border border-separator bg-surface-secondary">
          {typeof node.attrs?.language === 'string' &&
            node.attrs.language !== 'plaintext' && (
              <figcaption className="border-b border-separator px-3 py-1 text-xs text-muted">
                {node.attrs.language}
              </figcaption>
            )}
          <pre className="overflow-x-auto p-3 font-mono text-xs">
            <code>{kids}</code>
          </pre>
        </figure>
      );
    case 'taskList':
      return (
        <ul className="flex flex-col gap-1" data-type="taskList">
          {kids}
        </ul>
      );
    case 'taskItem':
      return (
        <li className="flex items-start gap-2">
          <input
            type="checkbox"
            checked={node.attrs?.checked === true}
            readOnly
            disabled
            className="mt-1"
          />
          <div className="min-w-0 flex-1">{kids}</div>
        </li>
      );
    case 'table':
      return (
        <div className="overflow-x-auto">
          <table className="min-w-full border-collapse text-sm">
            <tbody>{kids}</tbody>
          </table>
        </div>
      );
    case 'tableRow':
      return <tr>{kids}</tr>;
    case 'tableHeader':
    case 'tableCell': {
      const Cell = node.type === 'tableHeader' ? 'th' : 'td';
      const span = (v: unknown) => {
        const n = Number(v);
        return Number.isInteger(n) && n > 1 && n <= 1000 ? n : undefined;
      };
      const align = node.attrs?.align;
      return (
        <Cell
          colSpan={span(node.attrs?.colspan)}
          rowSpan={span(node.attrs?.rowspan)}
          className={`border border-separator px-2 py-1 align-top ${node.type === 'tableHeader' ? 'bg-surface-secondary text-left font-semibold' : ''}`}
          style={
            align === 'left' || align === 'center' || align === 'right'
              ? { textAlign: align }
              : undefined
          }
        >
          {kids}
        </Cell>
      );
    }
    case 'panel': {
      const kind: PanelKind = PANEL_KINDS.includes(node.attrs?.kind)
        ? node.attrs?.kind
        : 'info';
      return (
        <div
          className={`rounded-md border-l-4 px-3 py-2 ${PANEL_CLASS[kind]}`}
          data-panel={kind}
        >
          {kids}
        </div>
      );
    }
    case 'expand':
      return (
        <details className="rounded-md border border-separator px-3 py-2">
          <summary className="cursor-pointer font-medium">
            {typeof node.attrs?.title === 'string' ? node.attrs.title : ''}
          </summary>
          <div className="mt-2 flex flex-col gap-2">{kids}</div>
        </details>
      );
    case 'image':
      return <FileImage attrs={node.attrs ?? {}} />;
    case 'legacyMacro':
      return <LegacyMacro name={node.attrs?.name} />;
    case 'mention':
      return (
        <span className="rounded bg-accent-soft px-1 text-accent">
          @{typeof node.attrs?.label === 'string' ? node.attrs.label : '?'}
        </span>
      );
    case 'status': {
      const color: StatusColor = STATUS_COLORS.includes(node.attrs?.color)
        ? node.attrs?.color
        : 'neutral';
      return (
        <span
          className={`rounded px-1 text-[0.8em] font-semibold uppercase ${STATUS_CLASS[color]}`}
        >
          {String(node.attrs?.text ?? '')}
        </span>
      );
    }
    case 'date':
      return isIsoDate(node.attrs?.value) ? (
        <time
          dateTime={node.attrs.value}
          className="rounded bg-surface-tertiary px-1"
        >
          {node.attrs.value}
        </time>
      ) : null;
    case 'hardBreak':
      return <br />;
    case 'horizontalRule':
      return <hr className="border-border" />;
    case 'text':
      return <Marked node={node} />;
    default:
      return null; // unknown nodes are skipped, never rendered
  }
}

function Marked({ node }: { node: JSONContent }): ReactNode {
  let out: ReactNode = node.text ?? '';
  for (const mark of node.marks ?? []) {
    switch (mark.type) {
      case 'bold':
        out = <strong>{out}</strong>;
        break;
      case 'italic':
        out = <em>{out}</em>;
        break;
      case 'strike':
        out = <s>{out}</s>;
        break;
      case 'underline':
        out = <u>{out}</u>;
        break;
      case 'subscript':
        out = <sub>{out}</sub>;
        break;
      case 'superscript':
        out = <sup>{out}</sup>;
        break;
      case 'highlight': {
        // Only `#rrggbb` reaches the style attribute, so a colour cannot carry other CSS.
        const color = toHexColor(mark.attrs?.color);
        out = (
          <mark
            className={color ? 'text-inherit' : 'bg-warning-soft text-inherit'}
            style={color ? { backgroundColor: color } : undefined}
          >
            {out}
          </mark>
        );
        break;
      }
      case 'textStyle': {
        const color = toHexColor(mark.attrs?.color);
        if (color) out = <span style={{ color }}>{out}</span>;
        break;
      }
      case 'code':
        out = (
          <code className="rounded bg-surface-tertiary px-1 font-mono text-[0.9em]">
            {out}
          </code>
        );
        break;
      case 'link': {
        const href = safeHref(mark.attrs?.href);
        out = href ? (
          <a
            href={href}
            target="_blank"
            rel="noopener noreferrer nofollow"
            className="text-accent underline"
          >
            {out}
          </a>
        ) : (
          out
        );
        break;
      }
    }
  }
  return out;
}

const HEADING_CLASS = [
  'text-xl font-semibold',
  'text-lg font-semibold',
  'text-base font-semibold',
  'text-sm font-semibold',
  'text-sm font-semibold text-muted',
  'text-xs font-semibold uppercase text-muted',
];

const PANEL_CLASS: Record<PanelKind, string> = {
  info: 'border-accent bg-accent-soft',
  note: 'border-default bg-surface-secondary',
  tip: 'border-success bg-success-soft',
  success: 'border-success bg-success-soft',
  warning: 'border-warning bg-warning-soft',
  error: 'border-danger bg-danger-soft',
};

const STATUS_CLASS: Record<StatusColor, string> = {
  neutral: 'bg-surface-tertiary text-foreground',
  purple: 'bg-accent-soft text-accent',
  blue: 'bg-accent-soft text-accent',
  red: 'bg-danger-soft text-danger',
  yellow: 'bg-warning-soft text-warning',
  green: 'bg-success-soft text-success',
};

/** A stored image: files need the bearer token, so the bytes are fetched and shown from memory. */
function FileImage({ attrs }: { attrs: Record<string, unknown> }) {
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const fileId = isUuid(attrs.fileId) ? attrs.fileId : null;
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
  const alt = typeof attrs.alt === 'string' ? attrs.alt : '';
  const width = Number(attrs.width);
  // The image keeps its own size (up to the width of the text); a block around it does the
  // alignment, so a container that stretches its children cannot blow a small image up.
  const align =
    attrs.align === 'center'
      ? 'text-center'
      : attrs.align === 'right'
        ? 'text-right'
        : '';
  if (!fileId || failed)
    return (
      <p className="rounded-md border border-dashed border-separator px-3 py-2 text-xs text-muted">
        {alt || 'image'}
      </p>
    );
  return src ? (
    <div className={align}>
      {/* eslint-disable-next-line @next/next/no-img-element -- a blob URL, not something to optimise */}
      <img
        src={src}
        alt={alt}
        title={typeof attrs.title === 'string' ? attrs.title : undefined}
        width={Number.isInteger(width) && width > 0 ? width : undefined}
        className="inline-block h-auto max-w-full rounded-md align-top"
      />
    </div>
  ) : (
    <div
      className="h-24 animate-pulse rounded-md bg-surface-secondary"
      aria-busy
    />
  );
}

function LegacyMacro({ name }: { name: unknown }) {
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
