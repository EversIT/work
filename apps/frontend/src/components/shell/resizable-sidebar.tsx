'use client';

import { PanelLeftClose, PanelLeftOpen } from 'lucide-react';
import { useTranslations } from 'next-intl';
import {
  createContext,
  useContext,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';

/** How wide a sidebar may be dragged, and how wide it is in icon mode. */
export const SIDEBAR_MIN = 180;
export const SIDEBAR_MAX = 420;
export const SIDEBAR_DEFAULT = 240;
export const SIDEBAR_ICONS = 56;

type Layout = { width: number; icons: boolean };
const KEY = 'work.sidebar';
const DEFAULT: Layout = { width: SIDEBAR_DEFAULT, icons: false };

export const clampWidth = (w: number) =>
  Math.round(Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, w)));

/** The stored layout; anything unreadable is the default. */
export function parseLayout(raw: string | null): Layout {
  try {
    const v = JSON.parse(raw ?? '') as Partial<Layout>;
    return {
      width: typeof v.width === 'number' ? clampWidth(v.width) : DEFAULT.width,
      icons: v.icons === true,
    };
  } catch {
    return DEFAULT;
  }
}

// The layout lives in localStorage and is shared by every sidebar on the page; the server (and
// the first paint) use the default.
const listeners = new Set<() => void>();
let cached: { raw: string | null; layout: Layout } | null = null;
function read(): Layout {
  const raw = localStorage.getItem(KEY);
  if (!cached || cached.raw !== raw) cached = { raw, layout: parseLayout(raw) };
  return cached.layout;
}
function write(layout: Layout) {
  localStorage.setItem(KEY, JSON.stringify(layout));
  listeners.forEach((l) => l());
}
function subscribe(l: () => void) {
  listeners.add(l);
  window.addEventListener('storage', l);
  return () => {
    listeners.delete(l);
    window.removeEventListener('storage', l);
  };
}

const IconsContext = createContext(false);

/** The sidebar shows only icons: entries hide their labels (and show them as a tooltip). */
export function useSidebarIcons() {
  return useContext(IconsContext);
}

/**
 * A sidebar beside the page that can be dragged wider or narrower at its edge, or folded to its
 * icons. When the page has no sidebar it slides shut instead of vanishing, so the content glides
 * over rather than jumping.
 */
export function ResizableSidebar({
  open,
  children,
}: {
  open: boolean;
  children: React.ReactNode;
}) {
  const t = useTranslations('nav');
  const layout = useSyncExternalStore(subscribe, read, () => DEFAULT);
  const [dragging, setDragging] = useState<number | null>(null);
  const start = useRef<{ x: number; width: number } | null>(null);
  const width = dragging ?? layout.width;
  const shown = open ? (layout.icons ? SIDEBAR_ICONS : width) : 0;
  const setIcons = (icons: boolean) => write({ ...layout, icons });

  return (
    <aside
      className={`sticky top-0 hidden shrink-0 self-start overflow-hidden md:block md:h-[calc(100dvh-3.75rem)] ${
        dragging === null
          ? 'transition-[width] duration-200 ease-out motion-reduce:transition-none'
          : ''
      }`}
      style={{ width: shown }}
      aria-hidden={open ? undefined : true}
      inert={open ? undefined : true}
      data-testid="sidebar"
      data-icons={layout.icons ? 'true' : undefined}
    >
      <div
        className="relative flex h-full flex-col"
        style={{ width: layout.icons ? SIDEBAR_ICONS : width }}
      >
        <IconsContext.Provider value={layout.icons}>
          <div className="min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
            {children}
          </div>
        </IconsContext.Provider>
        <div
          className={`flex px-2 pb-1 ${layout.icons ? 'justify-center' : 'justify-end'}`}
        >
          <button
            type="button"
            onClick={() => setIcons(!layout.icons)}
            className="rounded-lg p-1.5 text-muted transition-colors hover:bg-default hover:text-foreground"
            aria-label={
              layout.icons ? t('expandSidebar') : t('collapseSidebar')
            }
            title={layout.icons ? t('expandSidebar') : t('collapseSidebar')}
            data-testid="sidebar-toggle"
          >
            {layout.icons ? (
              <PanelLeftOpen size={16} />
            ) : (
              <PanelLeftClose size={16} />
            )}
          </button>
        </div>
        {!layout.icons && (
          // The edge to drag; arrow keys move it too, a double click goes back to the default.
          <button
            type="button"
            aria-label={`${t('resizeSidebar')} (${width}px)`}
            data-testid="sidebar-resize"
            className={`absolute top-0 -right-1 z-10 h-full w-2 cursor-col-resize after:absolute after:inset-y-2 after:left-1/2 after:w-0.5 after:-translate-x-1/2 after:rounded-full after:transition-colors hover:after:bg-accent focus-visible:outline-none focus-visible:after:bg-accent ${dragging !== null ? 'after:bg-accent' : ''}`}
            onPointerDown={(e) => {
              e.preventDefault();
              e.currentTarget.setPointerCapture(e.pointerId);
              start.current = { x: e.clientX, width };
              setDragging(width);
            }}
            onPointerMove={(e) => {
              const s = start.current;
              if (s) setDragging(clampWidth(s.width + e.clientX - s.x));
            }}
            onPointerUp={() => {
              if (dragging !== null) write({ ...layout, width: dragging });
              start.current = null;
              setDragging(null);
            }}
            onDoubleClick={() => write({ ...layout, width: SIDEBAR_DEFAULT })}
            onKeyDown={(e) => {
              const by = e.shiftKey ? 40 : 16;
              if (e.key === 'ArrowLeft')
                write({ ...layout, width: clampWidth(width - by) });
              if (e.key === 'ArrowRight')
                write({ ...layout, width: clampWidth(width + by) });
            }}
          />
        )}
      </div>
    </aside>
  );
}
