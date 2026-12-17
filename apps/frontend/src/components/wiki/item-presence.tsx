'use client';

import { Eye, Pencil } from 'lucide-react';
import { useTranslations } from 'next-intl';
import type { ItemViewer } from '../../api/generated/model';
import { colorFor, initials } from '../../lib/presence';

/**
 * The people on a page listed in a folder, or somewhere below a subfolder: small round avatars,
 * a pencil for those editing, an eye for those only reading.
 */
export function ItemPresence({ viewers }: { viewers: ItemViewer[] }) {
  const t = useTranslations('wiki.presence');
  if (viewers.length === 0) return null;
  const shown = viewers.slice(0, 3);
  return (
    <ul
      className="flex shrink-0 -space-x-1.5"
      aria-label={t('onThisPage', { count: viewers.length })}
      title={viewers
        .map((v) => `${v.name} (${v.editing ? t('editing') : t('viewing')})`)
        .join(', ')}
      data-testid="wiki-item-presence"
    >
      {shown.map((v) => (
        <li key={v.user_id} className="relative">
          <span
            className="flex size-6 items-center justify-center rounded-full text-[0.6rem] font-semibold text-white ring-2 ring-surface"
            style={{ backgroundColor: colorFor(v.user_id) }}
          >
            {initials(v.name)}
          </span>
          <span
            aria-hidden
            className="absolute -right-0.5 -bottom-0.5 flex size-3 items-center justify-center rounded-full bg-surface text-muted ring-1 ring-separator"
          >
            {v.editing ? (
              <Pencil size={7} className="text-accent" />
            ) : (
              <Eye size={7} />
            )}
          </span>
          <span className="sr-only">
            {v.name}: {v.editing ? t('editing') : t('viewing')}
          </span>
        </li>
      ))}
      {viewers.length > shown.length && (
        <li className="flex size-6 items-center justify-center rounded-full bg-default text-[0.6rem] font-semibold ring-2 ring-surface">
          +{viewers.length - shown.length}
        </li>
      )}
    </ul>
  );
}
