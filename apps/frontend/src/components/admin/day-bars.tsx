'use client';

import { useLocale } from 'next-intl';
import { useState } from 'react';

/**
 * One measure over the last 30 days as thin bars in the accent colour: a single series, so no
 * legend, and hovering a day shows its date and value. A hidden table carries the same numbers
 * for screen readers.
 */
export function DayBars({
  label,
  days,
  values,
  height = 48,
  testId,
}: {
  label: string;
  /** `YYYY-MM-DD`, oldest first. */
  days: string[];
  values: number[];
  height?: number;
  testId?: string;
}) {
  const locale = useLocale();
  const [hover, setHover] = useState<number | null>(null);
  const max = Math.max(1, ...values);
  const fmt = (d: string) =>
    new Date(`${d}T00:00:00Z`).toLocaleDateString(locale, {
      day: 'numeric',
      month: 'short',
      timeZone: 'UTC',
    });
  const n = values.length;
  // A 2px gap between bars; each bar's hit target is its whole column.
  const w = 100 / n;
  return (
    <div className="relative" data-testid={testId}>
      <svg
        viewBox={`0 0 100 ${height}`}
        preserveAspectRatio="none"
        className="block h-12 w-full overflow-visible"
        role="img"
        aria-label={label}
        onPointerLeave={() => setHover(null)}
      >
        <line
          x1="0"
          x2="100"
          y1={height - 0.5}
          y2={height - 0.5}
          className="stroke-separator"
          strokeWidth="1"
          vectorEffect="non-scaling-stroke"
        />
        {values.map((v, i) => {
          const h = v === 0 ? 0 : Math.max(2, (v / max) * (height - 2));
          return (
            <g key={days[i]} onPointerEnter={() => setHover(i)}>
              <rect
                x={i * w}
                y={0}
                width={w}
                height={height}
                fill="transparent"
              />
              {h > 0 && (
                <rect
                  x={i * w + w * 0.15}
                  y={height - h}
                  width={w * 0.7}
                  height={h}
                  rx="0.6"
                  className={hover === i ? 'fill-accent' : 'fill-accent/55'}
                />
              )}
            </g>
          );
        })}
      </svg>
      {hover !== null && (
        <div
          className="pointer-events-none absolute -top-8 z-10 -translate-x-1/2 whitespace-nowrap rounded-md border border-separator bg-overlay px-2 py-1 text-xs shadow-md"
          style={{ left: `${(hover + 0.5) * w}%` }}
        >
          <span className="text-muted">{fmt(days[hover])}</span>{' '}
          <span className="font-semibold text-foreground">{values[hover]}</span>
        </div>
      )}
      <table className="sr-only">
        <caption>{label}</caption>
        <tbody>
          {values.map((v, i) => (
            <tr key={days[i]}>
              <th scope="row">{fmt(days[i])}</th>
              <td>{v}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
