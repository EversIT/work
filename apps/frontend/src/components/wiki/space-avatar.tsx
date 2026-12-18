import type { CSSProperties } from 'react';
import { useListWikiSpaces } from '../../api/generated/wiki/wiki';
import { body } from '../../lib/api';
import { useLogo } from '../../lib/logos';
import { useOptionalWorkspaceCtx } from '../shell/workspace-context';

/** A colour of its own for every space, the same everywhere the space appears. */
export function spaceHue(key: string): number {
  let h = 7;
  for (const c of key) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}

/** The space's gradient, for its avatar and the banner of its card. */
export function spaceGradient(key: string): CSSProperties {
  const h = spaceHue(key);
  return {
    backgroundImage: `linear-gradient(135deg, oklch(0.7 0.15 ${h}), oklch(0.55 0.18 ${(h + 45) % 360}))`,
  };
}

export function SpaceAvatar({
  spaceKey,
  className = 'size-9 text-xs',
}: {
  spaceKey: string;
  className?: string;
}) {
  // A logo of its own, when the space has one, instead of the key.
  const ctx = useOptionalWorkspaceCtx();
  const spaces = body(
    useListWikiSpaces(ctx?.workspaceId ?? '', {
      query: { enabled: !!ctx },
    }).data,
  );
  const logo = useLogo(
    ctx?.workspaceId,
    'wiki_space',
    spaces?.find((s) => s.key === spaceKey)?.id,
  );
  if (logo)
    return (
      <span
        aria-hidden
        className={`flex shrink-0 items-center justify-center overflow-hidden rounded-xl bg-surface shadow-sm ${className}`}
        data-testid="space-logo"
      >
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src={logo} alt="" className="size-full object-contain" />
      </span>
    );
  return (
    <span
      aria-hidden
      className={`flex shrink-0 items-center justify-center rounded-xl font-bold tracking-tight text-white shadow-sm ${className}`}
      style={spaceGradient(spaceKey)}
    >
      {spaceKey.slice(0, 3)}
    </span>
  );
}
