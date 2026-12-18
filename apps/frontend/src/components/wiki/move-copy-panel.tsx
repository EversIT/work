'use client';

import { Button, Input, ListBox, Spinner, toast } from '@heroui/react';
import { useQueryClient } from '@tanstack/react-query';
import { FileText, Folder, Home, Search } from 'lucide-react';
import { useRouter } from 'next/navigation';
import { useTranslations } from 'next-intl';
import { useEffect, useState } from 'react';
import type { PageOut } from '../../api/generated/model';
import {
  createWikiPage,
  moveWikiPage,
  useListWikiPages,
  useSearchWiki,
} from '../../api/generated/wiki/wiki';
import { body, errorKind, serverMessage } from '../../lib/api';
import { routes } from '../../lib/routes';
import { useWorkspaceCtx } from '../shell/workspace-context';
import { PanelDialog } from '../ui/panel-dialog';
import { refreshWiki } from './wiki-api';

/**
 * Where a page goes: move it, or put a copy there. The place is picked from the pages of the
 * space (found by title) or the top of the space.
 */
export function MoveCopyPanel({
  page,
  mode,
  spaceKey,
  onClose,
}: {
  page: PageOut;
  mode: 'move' | 'copy';
  spaceKey: string;
  onClose: () => void;
}) {
  const t = useTranslations('wiki');
  const te = useTranslations('errors');
  const ctx = useWorkspaceCtx();
  const qc = useQueryClient();
  const router = useRouter();
  const [text, setText] = useState('');
  const [debounced, setDebounced] = useState('');
  // `undefined`: nothing picked; `null`: the top of the space.
  const [target, setTarget] = useState<string | null | undefined>(undefined);
  const [pending, setPending] = useState(false);
  useEffect(() => {
    const id = setTimeout(() => setDebounced(text), 200);
    return () => clearTimeout(id);
  }, [text]);
  const searching = debounced.trim().length > 0;
  const found = body(
    useSearchWiki(
      ctx.workspace?.id ?? '',
      { title: debounced, space_id: page.space_id },
      { query: { enabled: !!ctx.workspace && searching } },
    ).data,
  );
  // Without a search: the pages at the top of the space.
  const top = body(
    useListWikiPages(page.space_id, undefined, {
      query: { enabled: !searching },
    }).data,
  );
  const hits = searching ? found : top;
  // A page cannot go below itself; the server checks the rest of its subtree.
  const options = (hits ?? []).filter((h) => h.id !== page.id);

  const submit = async () => {
    if (target === undefined) return;
    setPending(true);
    try {
      if (mode === 'move') {
        await moveWikiPage(page.id, { parent_id: target });
        toast.success(t('moved'));
        onClose();
      } else {
        const copy = body(
          await createWikiPage(page.space_id, {
            title: t('copyOf', { title: page.title }),
            parent_id: target,
            body: page.body,
          }),
        );
        toast.success(t('copied'));
        onClose();
        if (copy)
          router.push(routes.wikiPage(spaceKey, copy.number, copy.title));
      }
      await refreshWiki(qc, page.space_id);
    } catch (e) {
      toast.danger(serverMessage(e) ?? te(errorKind(e)));
    } finally {
      setPending(false);
    }
  };

  return (
    <PanelDialog
      isOpen
      onClose={onClose}
      title={t(mode === 'move' ? 'moveTitle' : 'copyTitle', {
        title: page.title,
      })}
      size="md"
      testId="wiki-move-copy"
      footer={
        <>
          <Button variant="tertiary" onPress={onClose}>
            {t('cancel')}
          </Button>
          <Button
            isPending={pending}
            isDisabled={target === undefined}
            onPress={() => void submit()}
            data-testid="wiki-move-copy-submit"
          >
            {t(mode === 'move' ? 'move' : 'copy')}
          </Button>
        </>
      }
    >
      <p className="mb-3 text-sm text-muted">
        {t(mode === 'move' ? 'moveHint' : 'copyHint')}
      </p>
      <div className="relative mb-2">
        <Search
          size={14}
          className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted"
          aria-hidden
        />
        <Input
          fullWidth
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder={t('findPlace')}
          aria-label={t('findPlace')}
          className="pl-8"
          data-testid="wiki-move-search"
        />
      </div>
      <ListBox
        aria-label={t('findPlace')}
        selectionMode="single"
        selectedKeys={target === undefined ? [] : [target ?? 'top']}
        onSelectionChange={(keys) => {
          const [k] = [...keys];
          setTarget(
            k === undefined ? undefined : k === 'top' ? null : String(k),
          );
        }}
        className="max-h-80 overflow-y-auto"
      >
        <ListBox.Item id="top" textValue={t('topOfSpace')}>
          <Home size={14} aria-hidden />
          {t('topOfSpace')}
        </ListBox.Item>
        {options.map((h) => (
          <ListBox.Item key={h.id} id={h.id} textValue={h.title}>
            {h.kind === 'folder' ? (
              <Folder size={14} aria-hidden />
            ) : (
              <FileText size={14} aria-hidden />
            )}
            {h.title}
          </ListBox.Item>
        ))}
      </ListBox>
      {!hits && <Spinner size="sm" aria-label={t('loading')} />}
    </PanelDialog>
  );
}
