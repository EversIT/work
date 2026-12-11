import type { CSSProperties } from 'react';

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
