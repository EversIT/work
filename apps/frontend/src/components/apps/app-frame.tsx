'use client';

import { Spinner, toast } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { useRouter } from 'next/navigation';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import {
  BridgeHostError,
  PROTOCOL,
  createBridgeHost,
  type Handlers,
  type HostContext,
  type NavigateTarget,
  type PortLike,
} from '../../lib/bridge/host';
import { routes } from '../../lib/routes';

/** The page did not say `ready` in this time: it is shown as not responding. */
export const READY_TIMEOUT_MS = 10_000;

type State = 'loading' | 'ready' | 'silent' | 'ended';

/**
 * Shows an app's page in a sandboxed frame and connects it to work through the bridge
 * (docs/bridge.md in the SDK). The frame gets no token and no network; it asks, and
 * `createBridgeHost` decides.
 *
 * `src` is the page's address on work's own origin (the shell's CSP allows `frame-src 'self'`).
 * `scopes` are the ones an administrator approved at install, never anything the page says.
 */
export function AppFrame({
  src,
  title,
  appName,
  scopes,
  context,
  maxHeight,
  handlers,
  onClose,
}: {
  src: string;
  title: string;
  /** Shown in front of the app's toasts, so that people know who is speaking. */
  appName: string;
  scopes: readonly string[];
  context: HostContext;
  maxHeight?: number;
  /** Keep this stable between renders (memoise it): a new object starts a new host. */
  handlers?: Handlers;
  /** `ui.close` of a page that sits in a dialog. */
  onClose?: () => void;
}) {
  const t = useTranslations('extensions.frame');
  const router = useRouter();
  const frame = useRef<HTMLIFrameElement>(null);
  const [state, setState] = useState<State>('loading');
  const [height, setHeight] = useState(240);
  // The frame is left out of the server-rendered HTML and created on the client together with the
  // listener for its `load`: a page that loaded earlier would say hello before anyone listens.
  const listening = useSyncExternalStore(
    () => () => undefined,
    () => true,
    () => false,
  );
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);

  // The host reads these when a page asks, so that it always answers from the latest values.
  const [latest] = useState(() => ({ context, appName, onClose }));
  useEffect(() => {
    Object.assign(latest, { context, appName, onClose });
  });
  const scopeKey = scopes.join(' ');

  const host = useMemo(() => {
    const go = (to: NavigateTarget) => {
      if (to.type === 'issue') router.push(routes.browse(to.key));
      else if (to.type === 'project') router.push(routes.workspace(to.key));
      else
        throw new BridgeHostError(
          'unsupported',
          'App pages cannot be opened yet',
        );
    };
    return createBridgeHost({
      scopes: scopeKey ? scopeKey.split(' ') : [],
      context: () => latest.context,
      maxHeight,
      handlers,
      ui: {
        resize: setHeight,
        // Text only, and always with the app's name in front.
        toast: (kind, message) => {
          const text = `${latest.appName}: ${message}`;
          if (kind === 'error') toast.danger(text);
          else if (kind === 'success') toast.success(text);
          else toast.info(text);
        },
        navigate: go,
        close: () => latest.onClose?.(),
      },
      onReady: () => {
        if (timer.current) clearTimeout(timer.current);
        setState('ready');
      },
      onEnd: () => setState('ended'),
    });
  }, [scopeKey, maxHeight, handlers, router, latest]);

  // The handshake: a page says `load`, and only the frame we made may say it. A layout effect, so
  // that the listener exists in the same commit that creates the frame.
  useLayoutEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const win = frame.current?.contentWindow;
      if (!win || event.source !== win) return;
      const m = event.data as { work?: unknown } | null;
      if (!m || typeof m !== 'object' || m.work !== 'load') return;
      const channel = new MessageChannel();
      // A MessagePort has what the host uses; its event type is wider than the host needs.
      host.connect(channel.port1 as unknown as PortLike);
      setState('loading');
      if (timer.current) clearTimeout(timer.current);
      timer.current = setTimeout(
        () => setState((s) => (s === 'ready' ? s : 'silent')),
        READY_TIMEOUT_MS,
      );
      // The page cannot name its origin, so "*" is the only way to reach it; the message holds nothing.
      win.postMessage(
        { work: 'hello', protocol: PROTOCOL, capabilities: host.capabilities },
        '*',
        [channel.port2],
      );
    };
    window.addEventListener('message', onMessage);
    return () => {
      window.removeEventListener('message', onMessage);
      if (timer.current) clearTimeout(timer.current);
      host.close();
    };
  }, [host]);

  // A page that never loads at all is silent too.
  useEffect(() => {
    timer.current = setTimeout(
      () => setState((s) => (s === 'loading' ? 'silent' : s)),
      READY_TIMEOUT_MS,
    );
    return () => {
      if (timer.current) clearTimeout(timer.current);
    };
  }, [src]);

  // Events: what changes around the page is pushed; business data is not.
  const { theme, locale } = context;
  const place = JSON.stringify([context.issue, context.project, context.args]);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) return;
    host.emit('theme.changed', theme);
  }, [host, theme.mode, theme.accent]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (first.current) return;
    host.emit('locale.changed', { locale });
  }, [host, locale]);
  useEffect(() => {
    if (first.current) return;
    host.emit('context.changed', latest.context);
  }, [host, place]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    first.current = false;
  }, []);

  // Hidden (another tab, scrolled away) or shown: the page can stop polling.
  useEffect(() => {
    const el = frame.current;
    if (!el) return;
    let inView = true;
    const send = () =>
      host.emit('visibility', {
        visible: inView && document.visibilityState === 'visible',
      });
    const io = new IntersectionObserver(([entry]) => {
      inView = entry.isIntersecting;
      send();
    });
    io.observe(el);
    document.addEventListener('visibilitychange', send);
    return () => {
      io.disconnect();
      document.removeEventListener('visibilitychange', send);
    };
  }, [host, listening]);

  return (
    <div className="relative" data-testid="app-frame" data-state={state}>
      {listening && (
        <iframe
          ref={frame}
          key={src}
          title={title}
          src={src}
          sandbox="allow-scripts"
          allow=""
          referrerPolicy="no-referrer"
          // No border of its own: an app's page reads as part of the panel it sits in.
          className="block w-full bg-surface"
          style={{ height, display: state === 'ended' ? 'none' : undefined }}
        />
      )}
      {state === 'loading' && (
        <div
          className="absolute inset-0 flex items-center justify-center gap-3 text-sm text-muted"
          data-testid="app-frame-loading"
        >
          <Spinner size="sm" />
          {t('loading')}
        </div>
      )}
      {(state === 'silent' || state === 'ended') && (
        <p
          role="alert"
          className="rounded-lg bg-danger/10 px-4 py-3 text-sm text-foreground"
          data-testid="app-frame-error"
        >
          {t(state === 'silent' ? 'silent' : 'ended', { name: appName })}
        </p>
      )}
    </div>
  );
}
