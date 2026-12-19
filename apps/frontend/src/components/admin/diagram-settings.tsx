'use client';

import { Button, Card, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { Shapes, Trash2, Upload } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useRef } from 'react';
import {
  getListShapeLibrariesQueryKey,
  useAddShapeLibrary,
  useDeleteShapeLibrary,
} from '../../api/generated/diagrams/diagrams';
import { errorKind, serverMessage } from '../../lib/api';
import { useShapeLibraries } from '../../lib/shape-libraries';

/** Shape libraries for the diagram editor: draw.io library files an admin adds for everybody. */
export function DiagramSettings() {
  const t = useTranslations('admin');
  const te = useTranslations('errors');
  const qc = useQueryClient();
  const { libraries } = useShapeLibraries();
  const add = useAddShapeLibrary();
  const del = useDeleteShapeLibrary();
  const input = useRef<HTMLInputElement>(null);
  const refresh = () =>
    qc.invalidateQueries({ queryKey: getListShapeLibrariesQueryKey() });
  const fail = (e: unknown) =>
    toast.danger(serverMessage(e) ?? te(errorKind(e)));

  return (
    <div className="flex max-w-3xl flex-col gap-4" data-testid="admin-diagrams">
      <Card>
        <Card.Header>
          <Card.Title>{t('diagrams.builtIn')}</Card.Title>
          <Card.Description>{t('diagrams.builtInHelp')}</Card.Description>
        </Card.Header>
      </Card>
      <Card>
        <Card.Header className="flex-row items-start justify-between gap-4">
          <div>
            <Card.Title>{t('diagrams.own')}</Card.Title>
            <Card.Description>{t('diagrams.ownHelp')}</Card.Description>
          </div>
          <Button
            size="sm"
            onPress={() => input.current?.click()}
            isPending={add.isPending}
            data-testid="library-add"
          >
            <Upload size={14} />
            {t('diagrams.add')}
          </Button>
          <input
            ref={input}
            type="file"
            accept=".xml,.drawio,.drawiolib,text/xml,application/xml"
            className="hidden"
            data-testid="library-input"
            onChange={async (e) => {
              const file = e.target.files?.[0];
              e.target.value = '';
              if (!file) return;
              if (file.size > 2 * 1024 * 1024) {
                toast.danger(t('diagrams.tooBig'));
                return;
              }
              const name =
                file.name.replace(/\.(xml|drawio|drawiolib)$/i, '').trim() ||
                'Shapes';
              try {
                await add.mutateAsync({
                  data: file,
                  params: { name: name.slice(0, 60) },
                });
                await refresh();
                toast.success(t('diagrams.added'));
              } catch (err) {
                fail(err);
              }
            }}
          />
        </Card.Header>
        <Card.Content>
          {libraries.length === 0 ? (
            <p className="text-sm text-muted" data-testid="library-empty">
              {t('diagrams.empty')}
            </p>
          ) : (
            <ul className="divide-y divide-separator">
              {libraries.map((l) => (
                <li
                  key={l.id}
                  className="flex items-center gap-3 py-2.5"
                  data-testid={`library-${l.name}`}
                >
                  <span className="flex size-8 items-center justify-center rounded-lg bg-accent-soft text-accent">
                    <Shapes size={16} />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium">{l.name}</p>
                    <p className="text-xs text-muted">
                      {t('diagrams.shapes', { count: l.shapes })}
                    </p>
                  </div>
                  <Button
                    isIconOnly
                    size="sm"
                    variant="ghost"
                    aria-label={t('diagrams.remove')}
                    onPress={async () => {
                      try {
                        await del.mutateAsync({ id: l.id });
                        await refresh();
                        toast.success(t('diagrams.removed'));
                      } catch (err) {
                        fail(err);
                      }
                    }}
                    data-testid={`library-remove-${l.name}`}
                  >
                    <Trash2 size={14} />
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </Card.Content>
      </Card>
    </div>
  );
}
