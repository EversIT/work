'use client';

import { useLocale } from 'next-intl';
import { useState } from 'react';

const fmtDay = (d: string, locale: string) =>
  new Date(`${d}T00:00:00Z`).toLocaleDateString(locale, {
    day: 'numeric',
    month: 'short',
    timeZone: 'UTC',
  });

const W = 600;

/** A table with the same numbers, for screen readers. */
function Numbers({
  label,
  rows,
}: {
  label: string;
  rows: [string, ...(string | number)[]][];
}) {
  return (
    <table className="sr-only">
      <caption>{label}</caption>
      <tbody>
        {rows.map((r) => (
          <tr key={r[0]}>
            <th scope="row">{r[0]}</th>
            {r.slice(1).map((c, i) => (
              <td key={i}>{c}</td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

function Tip({
  x,
  children,
}: {
  /** Left edge as a share of the width, 0 to 1. */
  x: number;
  children: React.ReactNode;
}) {
  return (
    <div
      className="pointer-events-none absolute -top-9 z-10 -translate-x-1/2 whitespace-nowrap rounded-md border border-separator bg-overlay px-2 py-1 text-xs shadow-md"
      style={{ left: `${Math.min(0.92, Math.max(0.08, x)) * 100}%` }}
    >
      {children}
    </div>
  );
}

/**
 * Bars over time, optionally two series (the second drawn narrower, in front). One axis, with
 * the top value written out and a hairline baseline.
 */
export function TimeBars({
  label,
  labels,
  values,
  second,
  unit,
  height = 140,
  testId,
}: {
  label: string;
  /** `YYYY-MM-DD`, oldest first. */
  labels: string[];
  values: number[];
  second?: number[];
  unit?: string;
  height?: number;
  testId?: string;
}) {
  const locale = useLocale();
  const [hover, setHover] = useState<number | null>(null);
  const max = Math.max(1, ...values, ...(second ?? []));
  const n = values.length;
  const w = W / n;
  const y = (v: number) => height - (v / max) * (height - 14);
  return (
    <div className="relative" data-testid={testId}>
      <span className="absolute top-0 left-0 text-[11px] text-muted">
        {max}
        {unit ? ` ${unit}` : ''}
      </span>
      <svg
        viewBox={`0 0 ${W} ${height}`}
        preserveAspectRatio="none"
        className="block w-full overflow-visible"
        style={{ height }}
        role="img"
        aria-label={label}
        onPointerLeave={() => setHover(null)}
      >
        <line
          x1="0"
          x2={W}
          y1={height - 0.5}
          y2={height - 0.5}
          className="stroke-separator"
          vectorEffect="non-scaling-stroke"
        />
        {values.map((v, i) => (
          <g key={labels[i]} onPointerEnter={() => setHover(i)}>
            <rect
              x={i * w}
              y={0}
              width={w}
              height={height}
              fill="transparent"
            />
            {v > 0 && (
              <rect
                x={i * w + w * 0.14}
                y={y(v)}
                width={w * 0.72}
                height={height - y(v)}
                rx="1.5"
                className={
                  hover === i
                    ? second
                      ? 'fill-muted/60'
                      : 'fill-accent'
                    : second
                      ? 'fill-muted/40'
                      : 'fill-accent/60'
                }
              />
            )}
            {second && second[i] > 0 && (
              <rect
                x={i * w + w * 0.3}
                y={y(second[i])}
                width={w * 0.4}
                height={height - y(second[i])}
                rx="1.5"
                className={hover === i ? 'fill-accent' : 'fill-accent/80'}
              />
            )}
          </g>
        ))}
      </svg>
      {hover !== null && (
        <Tip x={(hover + 0.5) / n}>
          <span className="text-muted">{fmtDay(labels[hover], locale)}</span>{' '}
          <span className="font-semibold">
            {second ? `${values[hover]} / ${second[hover]}` : values[hover]}
          </span>
        </Tip>
      )}
      <Numbers
        label={label}
        rows={labels.map((d, i) => [
          fmtDay(d, locale),
          values[i],
          ...(second ? [second[i]] : []),
        ])}
      />
    </div>
  );
}

/** One or two lines over time (a filled area under the first). */
export function Lines({
  label,
  labels,
  series,
  height = 140,
  testId,
}: {
  label: string;
  labels: string[];
  /** `null` leaves a gap (days that have not happened yet). */
  series: { name: string; values: (number | null)[]; dashed?: boolean }[];
  height?: number;
  testId?: string;
}) {
  const locale = useLocale();
  const [hover, setHover] = useState<number | null>(null);
  const all = series.flatMap((s) =>
    s.values.filter((v): v is number => v !== null),
  );
  const max = Math.max(1, ...all);
  const n = labels.length;
  const x = (i: number) => (n === 1 ? W / 2 : (i / (n - 1)) * W);
  const y = (v: number) => height - 4 - (v / max) * (height - 18);
  const path = (vals: (number | null)[]) =>
    vals
      .map((v, i) => (v === null ? null : `${x(i)},${y(v)}`))
      .reduce<string[]>((acc, p, i) => {
        if (p === null) return acc;
        acc.push(`${acc.length === 0 || vals[i - 1] === null ? 'M' : 'L'}${p}`);
        return acc;
      }, [])
      .join(' ');
  const first = series[0];
  const last = first.values.reduce<number>(
    (a, v, i) => (v === null ? a : i),
    0,
  );
  return (
    <div className="relative" data-testid={testId}>
      <span className="absolute top-0 left-0 text-[11px] text-muted">
        {max}
      </span>
      <svg
        viewBox={`0 0 ${W} ${height}`}
        preserveAspectRatio="none"
        className="block w-full overflow-visible"
        style={{ height }}
        role="img"
        aria-label={label}
        onPointerLeave={() => setHover(null)}
        onPointerMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setHover(
            Math.max(
              0,
              Math.min(
                n - 1,
                Math.round(((e.clientX - r.left) / r.width) * (n - 1)),
              ),
            ),
          );
        }}
      >
        <line
          x1="0"
          x2={W}
          y1={height - 0.5}
          y2={height - 0.5}
          className="stroke-separator"
          vectorEffect="non-scaling-stroke"
        />
        <path
          d={`${path(first.values)} L${x(last)},${height} L0,${height} Z`.replace(
            /^M/,
            'M',
          )}
          className="fill-accent/10"
        />
        {series.map((s, k) => (
          <path
            key={s.name}
            d={path(s.values)}
            fill="none"
            strokeWidth="2"
            vectorEffect="non-scaling-stroke"
            strokeDasharray={s.dashed ? '5 4' : undefined}
            className={k === 0 ? 'stroke-accent' : 'stroke-muted'}
          />
        ))}
        {hover !== null && (
          <line
            x1={x(hover)}
            x2={x(hover)}
            y1={0}
            y2={height}
            className="stroke-muted/50"
            vectorEffect="non-scaling-stroke"
          />
        )}
      </svg>
      {hover !== null && (
        <Tip x={hover / Math.max(1, n - 1)}>
          <span className="text-muted">{fmtDay(labels[hover], locale)}</span>{' '}
          {series.map((s) => (
            <span key={s.name} className="font-semibold">
              {s.values[hover] ?? '–'}{' '}
            </span>
          ))}
        </Tip>
      )}
      <Numbers
        label={label}
        rows={labels.map((d, i) => [
          fmtDay(d, locale),
          ...series.map((s) => s.values[i] ?? '–'),
        ])}
      />
    </div>
  );
}

/**
 * One dot per finished issue (when it was finished against how long it took), with lines for the
 * median and for the time within which most issues were finished.
 */
export function Scatter({
  label,
  points,
  from,
  to,
  median,
  p85,
  testId,
  height = 180,
}: {
  label: string;
  points: { date: string; days: number; key: string; title: string }[];
  /** First and last day of the window, `YYYY-MM-DD`. */
  from: string;
  to: string;
  median: number | null;
  p85: number | null;
  testId?: string;
  height?: number;
}) {
  const locale = useLocale();
  const [hover, setHover] = useState<number | null>(null);
  const t0 = Date.parse(`${from}T00:00:00Z`);
  const span = Math.max(1, Date.parse(`${to}T00:00:00Z`) - t0);
  const max = Math.max(1, p85 ?? 0, ...points.map((p) => p.days)) * 1.08;
  const x = (d: string) => ((Date.parse(`${d}T00:00:00Z`) - t0) / span) * W;
  const y = (v: number) => height - 4 - (v / max) * (height - 18);
  const line = (v: number | null, cls: string) =>
    v === null ? null : (
      <line
        x1="0"
        x2={W}
        y1={y(v)}
        y2={y(v)}
        strokeDasharray="5 4"
        vectorEffect="non-scaling-stroke"
        className={cls}
      />
    );
  return (
    <div className="relative" data-testid={testId}>
      <span className="absolute top-0 left-0 text-[11px] text-muted">
        {Math.round(max)}
      </span>
      <svg
        viewBox={`0 0 ${W} ${height}`}
        preserveAspectRatio="none"
        className="block w-full overflow-visible"
        style={{ height }}
        role="img"
        aria-label={label}
        onPointerLeave={() => setHover(null)}
      >
        <line
          x1="0"
          x2={W}
          y1={height - 0.5}
          y2={height - 0.5}
          className="stroke-separator"
          vectorEffect="non-scaling-stroke"
        />
        {line(p85, 'stroke-warning')}
        {line(median, 'stroke-accent')}
        {points.map((p, i) => (
          <ellipse
            key={p.key}
            cx={x(p.date)}
            cy={y(p.days)}
            rx={hover === i ? 5 : 3.5}
            ry={hover === i ? 5 : 3.5}
            className={hover === i ? 'fill-accent' : 'fill-accent/55'}
            onPointerEnter={() => setHover(i)}
          />
        ))}
      </svg>
      {hover !== null && (
        <Tip x={x(points[hover].date) / W}>
          <span className="font-semibold">{points[hover].key}</span>{' '}
          <span className="text-muted">
            {fmtDay(points[hover].date, locale)} · {points[hover].days}
          </span>
        </Tip>
      )}
      <Numbers
        label={label}
        rows={points.map((p) => [p.key, fmtDay(p.date, locale), p.days])}
      />
    </div>
  );
}

/** The colours of the layers, from the first status to the last (the last one is "done"). */
const LAYERS = [
  '#8590A2',
  '#2898BD',
  '#8270DB',
  '#E56910',
  '#357DE8',
  '#22A06B',
];
const layerColor = (i: number, count: number) =>
  i === count - 1 ? LAYERS[LAYERS.length - 1] : LAYERS[i % (LAYERS.length - 1)];

/**
 * A cumulative flow diagram: one stacked layer per status over time. Bands that widen show
 * work piling up in that status.
 */
export function StackedAreas({
  label,
  labels,
  names,
  rows,
  height = 180,
}: {
  label: string;
  labels: string[];
  /** The statuses, first to last. */
  names: string[];
  /** Per day, the issues in each status. */
  rows: number[][];
  height?: number;
}) {
  const locale = useLocale();
  const [hover, setHover] = useState<number | null>(null);
  const n = labels.length;
  const totals = rows.map((r) => r.reduce((a, b) => a + b, 0));
  const max = Math.max(1, ...totals);
  const x = (i: number) => (n === 1 ? W / 2 : (i / (n - 1)) * W);
  const y = (v: number) => height - 4 - (v / max) * (height - 18);
  // Layers are stacked from the last status (bottom) to the first (top).
  const layer = (k: number) => {
    const upper = rows.map((r) => r.slice(k).reduce((a, b) => a + b, 0));
    const lower = rows.map((r) => r.slice(k + 1).reduce((a, b) => a + b, 0));
    const top = upper.map((v, i) => `${x(i)},${y(v)}`);
    const bottom = lower.map((v, i) => `${x(i)},${y(v)}`).reverse();
    return `M${top.join(' L')} L${bottom.join(' L')} Z`;
  };
  return (
    <div className="relative">
      <span className="absolute top-0 left-0 text-[11px] text-muted">
        {max}
      </span>
      <svg
        viewBox={`0 0 ${W} ${height}`}
        preserveAspectRatio="none"
        className="block w-full overflow-visible"
        style={{ height }}
        role="img"
        aria-label={label}
        onPointerLeave={() => setHover(null)}
        onPointerMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setHover(
            Math.max(
              0,
              Math.min(
                n - 1,
                Math.round(((e.clientX - r.left) / r.width) * (n - 1)),
              ),
            ),
          );
        }}
      >
        {names.map((name, k) => (
          <path
            key={name}
            d={layer(k)}
            fill={layerColor(k, names.length)}
            fillOpacity="0.75"
          />
        ))}
        {hover !== null && (
          <line
            x1={x(hover)}
            x2={x(hover)}
            y1={0}
            y2={height}
            className="stroke-foreground/40"
            vectorEffect="non-scaling-stroke"
          />
        )}
      </svg>
      {hover !== null && (
        <Tip x={hover / Math.max(1, n - 1)}>
          <span className="text-muted">{fmtDay(labels[hover], locale)}</span>{' '}
          {names.map((name, k) => (
            <span key={name} className="font-semibold">
              {rows[hover][k]}{' '}
            </span>
          ))}
        </Tip>
      )}
      <ul className="mt-2 flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted">
        {names.map((name, k) => (
          <li key={name} className="inline-flex items-center gap-1.5">
            <i
              className="inline-block size-2.5 rounded-sm"
              style={{ background: layerColor(k, names.length) }}
            />
            {name}
          </li>
        ))}
      </ul>
      <Numbers
        label={label}
        rows={labels.map((d, i) => [fmtDay(d, locale), ...rows[i]])}
      />
    </div>
  );
}
