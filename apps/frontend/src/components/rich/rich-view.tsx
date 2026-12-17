'use client';

import { CheckIcon } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  Fragment,
  useContext,
  useEffect,
  useState,
  type CSSProperties,
  type ReactNode,
} from 'react';
import {
  isElement,
  isIsoDate,
  isText,
  safeHref,
  toDoc,
  toHexColor,
  type RichElement,
  type RichNode,
  type RichText,
} from '../../lib/rich';
import { headings } from '../../lib/wiki';
import {
  calloutClass,
  calloutStyle,
  calloutVariant,
  FileImage,
  LegacyMacro,
  StatusPill,
  HeadingsContext,
  TocList,
} from '../editor/shared';
import { ChildPages } from '../wiki/child-pages';
import { PropertiesReport } from '../wiki/properties-report';

/**
 * Draws a stored document with React elements. No HTML string is ever built or injected, so a
 * document cannot carry markup or script, whatever it contains; links are limited to http(s) and
 * mailto and always get `rel="noopener noreferrer nofollow"`. It does not load the editor, so
 * boards and lists stay light.
 */
/** Text size of a wiki page, shared by the read view and the editor so both look the same. */
export const pageTextClass = 'text-[0.95rem] leading-7';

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
      // Spacing, headings, lists, code and links come from `.rich-prose`, shared with the editor.
      className={`rich-prose ${className ?? ''}`}
      data-testid="rich-view"
    >
      <HeadingsContext.Provider value={headings(doc)}>
        <Blocks blocks={doc} />
      </HeadingsContext.Provider>
    </div>
  );
}

const INDENT_PX = 24;
const ORDERED = new Set([
  'decimal',
  'lower-alpha',
  'upper-alpha',
  'lower-roman',
  'upper-roman',
]);
const LIST_STYLES = new Set([...ORDERED, 'disc', 'circle', 'square']);

const indentOf = (b: RichElement) =>
  Number.isInteger(b.indent)
    ? Math.min(20, Math.max(0, b.indent as number))
    : 0;

/**
 * A run of blocks. Lists are flat (a block with `listStyleType` and `indent`, as Plate keeps them);
 * numbers are counted here per level. A toggle holds the following blocks indented deeper.
 */
function Blocks({ blocks }: { blocks: RichElement[] }): ReactNode {
  const out: ReactNode[] = [];
  // Per indent level: the list style and the number reached.
  const counters = new Map<number, { style: string; n: number }>();
  for (let i = 0; i < blocks.length; i++) {
    const b = blocks[i];
    const level = indentOf(b);
    const style = typeof b.listStyleType === 'string' ? b.listStyleType : null;
    if (!style) {
      // A block that is not a list item ends the lists at its level and deeper.
      for (const k of counters.keys()) if (k >= level) counters.delete(k);
    } else {
      for (const k of counters.keys()) if (k > level) counters.delete(k);
    }
    if (b.type === 'toggle' && !style) {
      const inner: RichElement[] = [];
      while (i + 1 < blocks.length && indentOf(blocks[i + 1]) > level)
        inner.push(blocks[++i]);
      out.push(
        <details
          key={i}
          className="rounded-md border border-separator px-3 py-2"
          style={indentStyle(level)}
        >
          <summary className="cursor-pointer font-medium">
            <Inlines nodes={b.children} />
          </summary>
          <div className="mt-2 flex flex-col gap-2">
            <Blocks
              blocks={inner.map((x) => ({
                ...x,
                indent: Math.max(0, indentOf(x) - level - 1) || undefined,
              }))}
            />
          </div>
        </details>,
      );
      continue;
    }
    if (style) {
      const prev = counters.get(level);
      const start = Number.isInteger(b.listStart)
        ? (b.listStart as number)
        : prev && prev.style === style
          ? prev.n + 1
          : 1;
      counters.set(level, { style, n: start });
      out.push(
        <ListItem
          key={i}
          block={b}
          style={style}
          number={start}
          level={level}
        />,
      );
      continue;
    }
    out.push(<Block key={i} block={b} style={indentStyle(level)} />);
  }
  return out;
}

function indentStyle(level: number): CSSProperties | undefined {
  return level > 0 ? { marginLeft: level * INDENT_PX } : undefined;
}

function alignStyle(b: RichElement): CSSProperties | undefined {
  return typeof b.align === 'string' &&
    ['left', 'center', 'right', 'justify'].includes(b.align)
    ? { textAlign: b.align as CSSProperties['textAlign'] }
    : undefined;
}

function ListItem({
  block,
  style,
  number,
  level,
}: {
  block: RichElement;
  style: string;
  number: number;
  level: number;
}) {
  const inner = (
    <Block block={{ ...block, listStyleType: undefined, indent: undefined }} />
  );
  // As in the editor: the text of level n starts n steps in, the marker sits in the step before.
  const place = { marginLeft: Math.max(1, level) * INDENT_PX, paddingLeft: 0 };
  if (style === 'todo') {
    const checked = block.checked === true;
    return (
      <div className="relative" style={place} data-list data-checked={checked}>
        {/* Drawn like the editor's checkbox; it can only be ticked while editing. */}
        <span className="absolute top-1 -left-6 grid size-4 place-content-center">
          <input
            type="checkbox"
            checked={checked}
            disabled
            tabIndex={-1}
            className={`col-start-1 row-start-1 size-4 appearance-none rounded-[4px] border shadow-xs ${
              checked ? 'border-pl-primary bg-pl-primary' : 'border-pl-input'
            }`}
          />
          {checked && (
            <CheckIcon
              className="pointer-events-none col-start-1 row-start-1 size-3.5 place-self-center text-pl-primary-foreground"
              aria-hidden
            />
          )}
        </span>
        <div className={checked ? 'text-pl-muted-foreground line-through' : ''}>
          {inner}
        </div>
      </div>
    );
  }
  const listStyleType = LIST_STYLES.has(style) ? style : 'disc';
  return ORDERED.has(style) ? (
    <ol start={number} style={{ ...place, listStyleType }} data-list>
      <li>{inner}</li>
    </ol>
  ) : (
    <ul style={{ ...place, listStyleType }} data-list>
      <li>{inner}</li>
    </ul>
  );
}

/** A block of a quote, callout or cell: text directly, or blocks. */
function Content({ nodes }: { nodes: RichNode[] }): ReactNode {
  const blocks = nodes.filter(isElement).filter((n) => !INLINE.has(n.type));
  return blocks.length > 0 ? (
    <Blocks blocks={blocks} />
  ) : (
    <Inlines nodes={nodes} />
  );
}

const INLINE = new Set(['a', 'mention', 'date', 'status']);
const HEADING_TAG = {
  h1: 'h2',
  h2: 'h3',
  h3: 'h4',
  h4: 'h5',
  h5: 'h6',
  h6: 'h6',
} as const;

function Block({
  block: b,
  style,
}: {
  block: RichElement;
  style?: CSSProperties;
}): ReactNode {
  switch (b.type) {
    case 'p':
      return (
        <p
          className="whitespace-pre-wrap"
          style={{ ...style, ...alignStyle(b) }}
        >
          <Inlines nodes={b.children} />
        </p>
      );
    case 'h1':
    case 'h2':
    case 'h3':
    case 'h4':
    case 'h5':
    case 'h6': {
      // One level below the page's own title, so the outline of the page stays right.
      const Tag = HEADING_TAG[b.type];
      return (
        <Tag
          className={`rich-${b.type}`}
          style={{ ...style, ...alignStyle(b) }}
        >
          <Inlines nodes={b.children} />
        </Tag>
      );
    }
    case 'blockquote':
      return (
        <blockquote style={style}>
          <Content nodes={b.children} />
        </blockquote>
      );
    case 'callout': {
      const kind = calloutVariant(b.variant);
      const { icon: Icon, className } = calloutStyle[kind];
      return (
        <div
          className={`${calloutClass} ${className}`}
          style={style}
          data-panel={kind}
        >
          <Icon className="mt-0.5 size-5 shrink-0" aria-hidden />
          <div className="min-w-0 flex-1">
            <Content nodes={b.children} />
          </div>
        </div>
      );
    }
    case 'toggle':
      return (
        <p className="font-medium" style={style}>
          <Inlines nodes={b.children} />
        </p>
      );
    case 'code_block': {
      const lang =
        typeof b.lang === 'string' && b.lang !== 'plaintext' ? b.lang : null;
      const code = b.children
        .filter(isElement)
        .map((line) =>
          line.children
            .filter(isText)
            .map((t) => t.text)
            .join(''),
        )
        .join('\n');
      return <CodeBlock code={code} lang={lang} style={style} />;
    }
    case 'table':
      return <Table table={b} style={style} />;
    case 'hr':
      return (
        <div className="rich-hr" style={style}>
          <hr />
        </div>
      );
    case 'img':
      return (
        <div style={style}>
          <FileImage
            fileId={b.fileId}
            alt={b.alt}
            width={b.width}
            align={b.align}
            diagram={b.diagram === true}
          />
        </div>
      );
    case 'legacy_macro':
      return <LegacyMacro name={b.name} />;
    case 'toc':
      return <Toc />;
    case 'child_pages':
      return <ChildPages />;
    case 'column_group':
      return (
        <div
          className="rich-columns my-2 flex w-full gap-6 max-md:flex-col"
          style={style}
        >
          <Blocks blocks={b.children.filter(isElement)} />
        </div>
      );
    case 'column':
      return (
        <div
          className="rich-column min-w-0"
          style={{ flex: `${columnShare(b.width)} 1 0` }}
        >
          <Blocks blocks={b.children.filter(isElement)} />
        </div>
      );
    case 'properties_report':
      return typeof b.label === 'string' && b.label ? (
        <PropertiesReport
          label={b.label}
          columns={Array.isArray(b.columns) ? (b.columns as string[]) : null}
        />
      ) : null;
    default:
      return null; // unknown nodes are skipped, never rendered
  }
}

/** A column's share of the row: its width in percent, or an equal share. */
export function columnShare(width: unknown): number {
  const n = typeof width === 'string' ? Number.parseFloat(width) : Number.NaN;
  return n > 0 && n <= 100 ? n : 1;
}

/** A table of contents in the text, from the headings of the text it is in. */
function Toc(): ReactNode {
  const t = useTranslations('editor');
  const items = useContext(HeadingsContext) ?? [];
  return items.length ? <TocList items={items} label={t('toc')} /> : null;
}

function Inlines({ nodes }: { nodes: RichNode[] }): ReactNode {
  return nodes.map((n, i) => <Inline key={i} node={n} />);
}

function Inline({ node }: { node: RichNode }): ReactNode {
  if (isText(node)) return <Marked leaf={node} />;
  if (!isElement(node)) return null;
  switch (node.type) {
    case 'a': {
      const href = safeHref(node.url);
      const kids = <Inlines nodes={node.children} />;
      return href ? (
        <a href={href} target="_blank" rel="noopener noreferrer nofollow">
          {kids}
        </a>
      ) : (
        kids
      );
    }
    case 'mention':
      return (
        <span className="rich-mention">
          @{typeof node.value === 'string' ? node.value : '?'}
        </span>
      );
    case 'status':
      return <StatusPill label={node.label} color={node.color} />;
    case 'date':
      return isIsoDate(node.date) ? (
        <time dateTime={node.date} className="rounded bg-surface-tertiary px-1">
          {node.date}
        </time>
      ) : null;
    default:
      return null;
  }
}

function Marked({ leaf }: { leaf: RichText }): ReactNode {
  // A line break typed with Shift+Enter is a `\n` in the text.
  const parts = leaf.text.split('\n');
  let out: ReactNode =
    parts.length === 1
      ? leaf.text
      : parts.map((p, i) => (
          <Fragment key={i}>
            {i > 0 && <br />}
            {p}
          </Fragment>
        ));
  if (leaf.code === true) out = <code>{out}</code>;
  if (leaf.kbd === true)
    out = (
      <kbd className="rounded border border-separator bg-surface-secondary px-1 text-[0.85em]">
        {out}
      </kbd>
    );
  if (leaf.bold === true) out = <strong>{out}</strong>;
  if (leaf.italic === true) out = <em>{out}</em>;
  if (leaf.underline === true) out = <u>{out}</u>;
  if (leaf.strikethrough === true) out = <s>{out}</s>;
  if (leaf.subscript === true) out = <sub>{out}</sub>;
  if (leaf.superscript === true) out = <sup>{out}</sup>;
  if (leaf.highlight === true)
    out = <mark className="bg-warning-soft text-inherit">{out}</mark>;
  // Only `#rrggbb` reaches the style attribute, so a colour cannot carry other CSS.
  const color = toHexColor(leaf.color);
  const background = toHexColor(leaf.backgroundColor);
  if (color || background)
    out = (
      <span
        style={{
          ...(color && { color }),
          ...(background && { backgroundColor: background }),
        }}
      >
        {out}
      </span>
    );
  return out;
}

/** Width of a column without a size of its own, in the editor and here (Plate's default). */
const COLUMN_PX = 120;

/**
 * A table as the editor draws it: columns someone sized keep their width; a table nobody sized
 * fills the width with equal columns.
 */
function Table({
  table,
  style,
}: {
  table: RichElement;
  style?: CSSProperties;
}) {
  const rows = table.children.filter(isElement);
  const given = Array.isArray(table.colSizes)
    ? (table.colSizes as unknown[])
    : [];
  const sized = given.some((n) => typeof n === 'number' && n > 0);
  const sizes = given.map((n) =>
    typeof n === 'number' && n > 0 ? n : COLUMN_PX,
  );
  return (
    <div className="rich-table overflow-x-auto" style={style}>
      <table
        className="table-fixed border-collapse"
        style={
          sized
            ? { width: sizes.reduce((a, n) => a + n, 0) }
            : { width: '100%' }
        }
      >
        {sized && (
          <colgroup>
            {sizes.map((n, i) => (
              <col key={i} style={{ width: n }} />
            ))}
          </colgroup>
        )}
        <tbody>
          {rows.map((row, r) => (
            <tr key={r}>
              {row.children.filter(isElement).map((cell, c) => {
                const Cell = cell.type === 'th' ? 'th' : 'td';
                const bg = toHexColor(cell.background);
                return (
                  <Cell
                    key={c}
                    colSpan={
                      Number.isInteger(cell.colSpan)
                        ? (cell.colSpan as number)
                        : undefined
                    }
                    rowSpan={
                      Number.isInteger(cell.rowSpan)
                        ? (cell.rowSpan as number)
                        : undefined
                    }
                    style={bg ? { backgroundColor: bg } : undefined}
                  >
                    <Content nodes={cell.children} />
                  </Cell>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

type Hast =
  | { type: 'text'; value: string }
  | { type: 'element'; properties?: { className?: string[] }; children: Hast[] }
  | { type: 'root'; children: Hast[] };

function HastNodes({ nodes }: { nodes: Hast[] }): ReactNode {
  return nodes.map((n, i) =>
    n.type === 'text' ? (
      n.value
    ) : n.type === 'element' ? (
      <span key={i} className={n.properties?.className?.join(' ')}>
        <HastNodes nodes={n.children} />
      </span>
    ) : null,
  );
}

/**
 * Code as in the editor, coloured by the same highlighter. The highlighter is loaded only when a
 * page has code, so a board full of cards does not pay for it.
 */
function CodeBlock({
  code,
  lang,
  style,
}: {
  code: string;
  lang: string | null;
  style?: CSSProperties;
}) {
  const [tree, setTree] = useState<Hast[] | null>(null);
  useEffect(() => {
    let live = true;
    void import('lowlight').then(({ common, createLowlight }) => {
      const low = createLowlight(common);
      const result =
        lang && low.registered(lang)
          ? low.highlight(lang, code)
          : low.highlightAuto(code);
      if (live) setTree((result as { children: Hast[] }).children);
    });
    return () => {
      live = false;
    };
  }, [code, lang]);
  return (
    <div className="relative" style={style}>
      <pre>
        <code>{tree ? <HastNodes nodes={tree} /> : code}</code>
      </pre>
      {lang && (
        <span className="absolute top-1 right-2 select-none text-xs text-muted">
          {lang}
        </span>
      )}
    </div>
  );
}
