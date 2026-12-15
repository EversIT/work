'use client';

import { Chip } from '@heroui/react';
import { useLocale, useTranslations } from 'next-intl';
import type { ScopeOut } from '../../../api/generated/model';
import { isSensitiveScope, pickText, scopeKey } from '../../../lib/extensions';

/**
 * What an app may do, in plain words, each with the reason the app gives. Scopes that are new
 * with an update are marked, and those that change something or reach outside work are
 * highlighted: this list is what an administrator agrees to.
 */
export function ScopeList({
  scopes,
  egress = [],
  newScopes = [],
}: {
  scopes: ScopeOut[];
  egress?: string[];
  newScopes?: string[];
}) {
  const t = useTranslations('extensions');
  const locale = useLocale();
  if (scopes.length === 0 && egress.length === 0) {
    return <p className="text-sm text-muted">{t('scopes.none')}</p>;
  }
  return (
    <div className="flex flex-col gap-3" data-testid="app-scopes">
      <ul className="flex flex-col gap-2">
        {scopes.map((s) => (
          <li
            key={s.scope}
            data-testid={`scope-${scopeKey(s.scope)}`}
            className={`rounded-lg border px-3 py-2 ${
              isSensitiveScope(s.scope)
                ? 'border-warning/50 bg-warning/5'
                : 'border-separator'
            }`}
          >
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-sm font-medium text-foreground">
                {t(`scope.${scopeKey(s.scope)}`)}
              </span>
              <code className="text-xs text-muted">{s.scope}</code>
              {newScopes.includes(s.scope) && (
                <Chip size="sm" variant="soft" color="warning">
                  <Chip.Label>{t('scopes.new')}</Chip.Label>
                </Chip>
              )}
            </div>
            <p className="mt-0.5 text-xs text-muted">
              {pickText(s.reason, locale)}
            </p>
          </li>
        ))}
      </ul>
      {egress.length > 0 && (
        <div data-testid="app-egress">
          <p className="text-sm font-medium text-foreground">
            {t('scopes.egress')}
          </p>
          <ul className="mt-1 flex flex-wrap gap-2">
            {egress.map((h) => (
              <li key={h}>
                <code className="rounded bg-surface-secondary px-2 py-1 text-xs">
                  {h}
                </code>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}
