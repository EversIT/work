import { spaceGradient } from '../wiki/space-avatar';

/** A project's mark: its initials on a colour of its own, the same wherever it appears. */
export function ProjectAvatar({
  name,
  slug,
  className = 'size-9 text-sm',
}: {
  name: string;
  slug: string;
  className?: string;
}) {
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
