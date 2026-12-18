'use client';

import type { PlateEditor } from 'platejs/react';
import type { Range } from 'platejs';
import { Button, toast } from '@heroui/react';
import { useTranslations } from 'next-intl';
import { useRef, useState } from 'react';
import { useAiStatus, streamAi } from '../../lib/ai';
import type { RewriteOut } from '../../api/generated/model';
import { errorKind, serverMessage } from '../../lib/api';
import { cleanDoc, isEmptyDoc, toDoc, type Doc } from '../../lib/rich';
import { PanelDialog } from '../ui/panel-dialog';
import { RichView } from './rich-view';

const ACTIONS = [
  'improve',
  'fix_spelling',
  'shorten',
  'expand',
  'friendly',
  'professional',
] as const;

type Proposal = {
  /** The answer once it is complete; until then `live` shows what has been written so far. */
  result: RewriteOut | null;
  live: string;
  /** The selection the proposal is for, or `null` for the whole text. */
  range: Range | null;
  /** What was sent: a selection's text, or the whole document. */
  before: string | Doc;
};

/**
 * "Write with AI" for the editor bar: improve, shorten, fix, change the tone or translate the selection
 * (or the whole text when nothing is selected). The result is shown next to the original with Accept and
 * Discard; nothing is replaced until the person accepts.
 */
export function AiWriting({ editor }: { editor: PlateEditor }) {
  const t = useTranslations('ai');
  const te = useTranslations('errors');
  const status = useAiStatus();
  const [busy, setBusy] = useState(false);
  const [proposal, setProposal] = useState<Proposal | null>(null);
  const abort = useRef<AbortController | null>(null);
  if (!status) return null;

  const close = () => {
    abort.current?.abort();
    abort.current = null;
    setProposal(null);
    setBusy(false);
  };

  const translate = status.languages;

  const fail = (e: unknown) => {
    const kind = errorKind(e);
    toast.danger(
      serverMessage(e) ?? (kind === 'generic' ? t('unavailable') : te(kind)),
    );
  };

  const run = async (choice: string) => {
    const [action, language] = choice.split(':');
    const selection = editor.selection;
    const partial = !!selection && !editor.api.isCollapsed();
    const text = partial ? editor.api.string(selection) : '';
    const doc = cleanDoc(editor.children as Doc);
    if (partial ? !text.trim() : isEmptyDoc(doc)) {
      toast.warning(t('nothingToWrite'));
      return;
    }
    setBusy(true);
    // The proposal opens at once and fills up while the model writes.
    const ac = new AbortController();
    abort.current = ac;
    setProposal({
      result: null,
      live: '',
      range: partial ? selection : null,
      before: partial ? text : doc,
    });
    try {
      const res = await streamAi<RewriteOut>(
        '/ai/text',
        { action, language, ...(partial ? { text } : { document: doc }) },
        {
          signal: ac.signal,
          onText: (live) =>
            setProposal((p) =>
              p && abort.current === ac ? { ...p, live } : p,
            ),
        },
      );
      if (abort.current === ac)
        setProposal((p) => (p ? { ...p, result: res } : p));
    } catch (e) {
      if (ac.signal.aborted) return;
      setProposal(null);
      fail(e);
    } finally {
      if (abort.current === ac) {
        abort.current = null;
        setBusy(false);
      }
    }
  };

  const accept = () => {
    if (!proposal?.result) return;
    const { range, before, result } = proposal;
    const nodes = toDoc(result.document);
    // The text may have been edited while the proposal was open: then it no longer fits.
    let unchanged = false;
    try {
      unchanged = range
        ? editor.api.string(range) === before
        : JSON.stringify(cleanDoc(editor.children as Doc)) ===
          JSON.stringify(before);
    } catch {
      unchanged = false; // the selected text is gone
    }
    if (!unchanged) {
      toast.warning(t('changed'));
    } else if (range) {
      editor.tf.select(range);
      editor.tf.focus();
      // One paragraph replacing a selection inside a paragraph stays inline.
      if (nodes.length === 1 && nodes[0].type === 'p')
        editor.tf.insertFragment(nodes[0].children as never);
      else editor.tf.insertFragment(nodes as never);
    } else {
      editor.tf.setValue(nodes as never);
      editor.tf.focus();
    }
    setProposal(null);
  };

  return (
    // The dialog is rendered through a portal but its events still bubble through here to the toolbar,
    // which cancels `mousedown` to keep the editor's focus: stop them before they get there.
    <span
      role="presentation"
      onMouseDown={(e) => e.stopPropagation()}
      className="contents"
    >
      <select
        aria-label={t('writing')}
        data-testid="ai-writing"
        value=""
        disabled={busy}
        onMouseDown={(e) => e.stopPropagation()}
        onChange={(e) => e.target.value && run(e.target.value)}
        className="h-8 w-28 rounded-sm bg-transparent px-2 text-sm text-foreground hover:bg-default-hover focus:outline-none"
      >
        <option value="">{busy ? '…' : `✦ ${t('writing')}`}</option>
        {ACTIONS.map((a) => (
          <option key={a} value={a}>
            {t(`rewrite.${a}`)}
          </option>
        ))}
        {translate.map((l) => (
          <option key={l.code} value={`translate:${l.code}`}>
            {t('translateTo', { language: l.name })}
          </option>
        ))}
      </select>
      <span aria-hidden className="mx-1 h-5 w-px bg-border" />
      {proposal && (
        <PanelDialog
          isOpen
          onClose={close}
          title={t('rewriteTitle')}
          size="md"
          testId="ai-writing-dialog"
          footer={
            <>
              <Button
                variant="primary"
                onPress={accept}
                isDisabled={!proposal.result}
                data-testid="ai-accept"
              >
                {t('accept')}
              </Button>
              <Button variant="tertiary" onPress={close}>
                {proposal.result ? t('discard') : t('stop')}
              </Button>
            </>
          }
        >
          <div className="flex flex-col gap-4 pb-2">
            <div>
              <p className="mb-1 text-xs font-medium text-muted">
                {t('before')}
              </p>
              <div className="rounded-md border border-separator p-3">
                {typeof proposal.before === 'string' ? (
                  <p className="whitespace-pre-wrap text-sm">
                    {proposal.before}
                  </p>
                ) : (
                  <RichView value={proposal.before} />
                )}
              </div>
            </div>
            <div>
              <p className="mb-1 text-xs font-medium text-muted">
                {t('after')}
              </p>
              <div className="rounded-md border border-accent p-3">
                {proposal.result ? (
                  <RichView value={proposal.result.document} />
                ) : (
                  <p
                    className="whitespace-pre-wrap text-sm"
                    data-testid="ai-live"
                    aria-live="polite"
                  >
                    {proposal.live}
                    <span aria-hidden className="animate-pulse">
                      ▍
                    </span>
                  </p>
                )}
              </div>
            </div>
            <p className="text-xs text-muted">{t('reviewHint')}</p>
          </div>
        </PanelDialog>
      )}
    </span>
  );
}
