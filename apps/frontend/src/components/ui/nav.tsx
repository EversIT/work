'use client';

import { ArrowLeft } from 'lucide-react';
import Link from 'next/link';

/**
 * The pieces every sidebar is made of (project, wiki space, settings), so the apps look alike:
 * a link back, a card saying where you are, section labels and entries with an icon.
 */

type IconType = React.ComponentType<{ size?: number; className?: string }>;

/** One entry: an icon and a label; the open one has a soft fill. */
export function NavItem({
  href,
  active,
  icon: Icon,
  children,
  testId,
  onClick,
  trailing,
  compact = false,
}: {
  href: string;
  active: boolean;
  icon: IconType;
  children: React.ReactNode;
  testId?: string;
  onClick?: () => void;
  /** Something at the end of the row, such as a count. */
  trailing?: React.ReactNode;
  /** Same height on touch screens too (strips that scroll sideways). */
  compact?: boolean;
}) {
  return (
    <Link
      href={href}
      onClick={onClick}
      data-testid={testId}
      aria-current={active ? 'page' : undefined}
      className={`group flex shrink-0 items-center gap-2.5 rounded-lg px-2.5 text-[13px] transition-colors duration-150 ${
        compact ? 'h-8' : 'h-10 md:h-8'
      } ${
        active
          ? 'bg-accent-soft font-medium text-foreground'
          : 'text-foreground/80 hover:bg-default/70 hover:text-foreground'
      }`}
    >
      <Icon
        size={16}
        className={
          active ? 'text-accent' : 'text-muted group-hover:text-foreground'
        }
      />
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {trailing}
    </Link>
  );
}

/** The small label above a group of entries. */
export function NavLabel({ children }: { children: React.ReactNode }) {
  return (
    <p className="px-2.5 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wider text-muted/80">
      {children}
    </p>
  );
}

/** "← All projects": back to the level above. */
export function BackLink({
  href,
  children,
  testId,
  onClick,
}: {
  href: string;
  children: React.ReactNode;
  testId?: string;
  onClick?: () => void;
}) {
  return (
    <Link
      href={href}
      onClick={onClick}
      data-testid={testId}
      className="flex h-8 items-center gap-2 rounded-lg px-2.5 text-xs font-medium text-muted transition-colors hover:bg-default hover:text-foreground"
    >
      <ArrowLeft size={14} />
      {children}
    </Link>
  );
}

/** The card at the top of a sidebar: what you are in, with its avatar. */
export function SidebarHeader({
  avatar,
  title,
  caption,
  titleTestId,
  action,
}: {
  avatar: React.ReactNode;
  title: React.ReactNode;
  caption?: React.ReactNode;
  titleTestId?: string;
  /** A button at the right edge, such as "new page". */
  action?: React.ReactNode;
}) {
  return (
    <div className="flex items-center gap-2.5 rounded-xl border border-separator bg-surface p-2.5 shadow-xs">
      {avatar}
      <div className="min-w-0 flex-1">
        <p
          className="truncate text-sm font-semibold text-foreground"
          data-testid={titleTestId}
        >
          {title}
        </p>
        {caption && <p className="truncate text-xs text-muted">{caption}</p>}
      </div>
      {action}
    </div>
  );
}

/** A square with initials, coloured like the app you are in. */
export function InitialsAvatar({ initials }: { initials: string }) {
  return (
    <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-gradient-to-br from-accent-hover to-accent text-sm font-bold text-accent-foreground shadow-sm">
      {initials}
    </span>
  );
}
