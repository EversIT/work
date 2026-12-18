/**
 * The pieces the start pages of the apps (Home, a workspace, the wiki) are made of, so they read
 * alike: a soft glow behind the header, section headings with a count, dashed empty states.
 */

import type { LucideIcon } from 'lucide-react';

/** The page's ground: a glow in the app's colour behind the header. */
export function GlowPage({ children }: { children: React.ReactNode }) {
  return (
    <div className="relative isolate">
      <div
        aria-hidden
        className="pointer-events-none absolute inset-x-0 top-0 -z-10 h-72 rounded-t-xl bg-[radial-gradient(60%_100%_at_50%_0%,color-mix(in_oklab,var(--accent)_14%,transparent),transparent)]"
      />
      {children}
    </div>
  );
}

/** A section's heading: small capitals, with how many things are in it. */
export function SectionTitle({
  children,
  count,
  inline,
  action,
}: {
  children: React.ReactNode;
  count?: number;
  inline?: boolean;
  /** A link at the right end, such as "Show all". */
  action?: React.ReactNode;
}) {
  return (
    <div
      className={`flex items-center justify-between gap-2 ${inline ? '' : 'mb-3'}`}
    >
      <h2 className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted">
        {children}
        {count !== undefined && count > 0 && (
          <span className="rounded-full bg-default px-2 py-0.5 text-[11px] font-medium tracking-normal">
            {count}
          </span>
        )}
      </h2>
      {action}
    </div>
  );
}

/**
 * Where a list would be, when it is empty: a dashed frame with an optional icon and title, and a
 * line that says what to do. The same everywhere, so empty pages read alike.
 */
export function EmptyState({
  children,
  testId,
  icon: Icon,
  title,
}: {
  children?: React.ReactNode;
  testId?: string;
  icon?: LucideIcon;
  title?: React.ReactNode;
}) {
  return (
    <div
      className="flex flex-col items-center gap-2 rounded-2xl border border-dashed border-separator px-6 py-10 text-center text-sm text-muted"
      data-testid={testId}
    >
      {Icon && <Icon size={24} aria-hidden className="text-muted" />}
      {title && <p className="font-semibold text-foreground">{title}</p>}
      {children && <p className="max-w-md">{children}</p>}
    </div>
  );
}

/** A framed list of rows on the page's surface. */
export function ListCard({
  children,
  testId,
  as: Tag = 'ul',
}: {
  children: React.ReactNode;
  testId?: string;
  as?: 'ul' | 'ol';
}) {
  return (
    <Tag
      className="divide-y divide-separator overflow-hidden rounded-2xl border border-separator bg-surface shadow-xs"
      data-testid={testId}
    >
      {children}
    </Tag>
  );
}
