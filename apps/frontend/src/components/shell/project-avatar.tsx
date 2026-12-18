import { useLogo } from '../../lib/logos';
import { spaceGradient } from '../wiki/space-avatar';
import { useOptionalWorkspaceCtx } from './workspace-context';

/** A project's mark: its initials on a colour of its own, the same wherever it appears. */
export function ProjectAvatar({
  name,
  slug,
  className = 'size-9 text-sm',
  workspaceId,
  listId,
}: {
  name: string;
  slug: string;
  className?: string;
  /** Where the project is, when it is not in the workspace the page is in (the home page). */
  workspaceId?: string;
  listId?: string;
}) {
  // A logo of its own, when the project has one, instead of the initials.
  const ctx = useOptionalWorkspaceCtx();
  const logo = useLogo(
    workspaceId ?? ctx?.workspaceId,
    'list',
    listId ?? ctx?.lists.find((l) => l.slug === slug)?.id,
  );
  if (logo)
    return (
      <span
        aria-hidden
        className={`flex shrink-0 items-center justify-center overflow-hidden rounded-lg bg-surface shadow-sm ${className}`}
        data-testid="project-logo"
      >
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src={logo} alt="" className="size-full object-contain" />
      </span>
    );
  return (
    <span
      aria-hidden
      className={`flex shrink-0 items-center justify-center rounded-lg font-bold tracking-tight text-white shadow-sm ${className}`}
      style={spaceGradient(slug)}
    >
      {name.slice(0, 2).toUpperCase()}
    </span>
  );
}
