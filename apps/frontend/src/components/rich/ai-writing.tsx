'use client';

import type { PlateEditor } from 'platejs/react';
import {
  Button,
  Dropdown,
  Spinner,
  buttonVariants,
  toast,
} from '@heroui/react';
import { Sparkles } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEffect, useRef, useState } from 'react';
import { useAiStatus, streamAi } from '../../lib/ai';
import type { RewriteOut } from '../../api/generated/model';
import { errorKind, serverMessage } from '../../lib/api';
import { cleanDoc, isEmptyDoc, toDoc, type Doc } from '../../lib/rich';
import { markdownToDoc } from '../editor/markdown';

const ACTIONS = [
  'improve',
  'fix_spelling',
  'user_story',
  'acceptance',
  'steps',
  'simplify',
  'shorten',
  'expand',
  'friendly',
  'professional',
] as const;

/** Suggested prompts, as Atlassian offers them: each has an instruction in `ai.promptText.<id>`. */
export const PROMPTS = [
  'continue',
  'summarize',
  'userStory',
  'acceptance',
  'subtasks',
  'edgeCases',
  'simple',
] as const;

export type AiCommand = {
  /** `improve`, `translate` ... or `write` (do what `instruction` says). */
  action: string;
  language?: string;
  instruction?: string;
};

type Controller = { run: (cmd: AiCommand) => void; ask: () => void };
const controllers = new WeakMap<object, Controller>();
const named = new Map<string, PlateEditor>();

/** Starts an AI command in an editor from outside its toolbar (the `/` menu). */
export const aiEditor = {
  run: (editor: PlateEditor, cmd: AiCommand) =>
    controllers.get(editor)?.run(cmd),
  ask: (editor: PlateEditor) => controllers.get(editor)?.ask(),
  /** Lets a field be found by name (`card:<id>:<slug>`) from outside, e.g. by the issue's AI menu. */
  name(key: string, editor: PlateEditor) {
    named.set(key, editor);
    return () => {
      if (named.get(key) === editor) named.delete(key);
    };
  },
  /** Runs a command in a named editor; `false` when there is none (the field is not on screen). */
  runNamed(key: string, cmd: AiCommand) {
    const editor = named.get(key);
    if (!editor || !controllers.has(editor)) return false;
    controllers.get(editor)!.run(cmd);
    return true;
  },
};

/**
 * Writes into the editor itself while the model answers, and can take it all back. Three places:
 * the whole text (nothing selected: it is rewritten), the blocks of the selection (they are replaced)
 * or after the caret's block (new text is added; an empty block is used up). Every new piece swaps the
 * blocks written so far for the new ones, counted by index, so nothing is left behind.
 */
function makeWriter(editor: PlateEditor, mode: 'whole' | 'range' | 'cursor') {
  const original = cleanDoc(editor.children as Doc);
  const sel = editor.selection;
  const first = sel ? Math.min(sel.anchor.path[0], sel.focus.path[0]) : 0;
  const last = sel
    ? Math.max(sel.anchor.path[0], sel.focus.path[0])
    : editor.children.length - 1;
  let from = 0;
  let replaced: unknown[] = [];
  if (mode === 'range') {
    from = first;
    replaced = editor.children.slice(first, last + 1);
  } else if (mode === 'cursor') {
    const idx = sel ? last : editor.children.length - 1;
    const block = editor.children[idx];
    const empty = !!block && editor.api.string([idx]).length === 0;
    from = empty ? idx : idx + 1;
    replaced = empty ? [block] : [];
  }
  let count = replaced.length;

  const swap = (nodes: unknown[]) => {
    // Insert first, remove after: the editor is never without a block.
    if (nodes.length) editor.tf.insertNodes(nodes as never, { at: [from] });
    for (let i = 0; i < count; i++)
      editor.tf.removeNodes({ at: [from + nodes.length] });
    count = nodes.length;
  };

  return {
    write(nodes: Doc) {
      if (mode === 'whole') editor.tf.setValue(nodes as never);
      else swap(nodes);
    },
    undo() {
      if (mode === 'whole') editor.tf.setValue(original as never);
      else swap(replaced);
    },
    done() {},
  };
}

type Phase = 'idle' | 'ask' | 'writing' | 'review';

/**
 * "Write with AI" in the editor bar, as in Atlassian's editor: pick an action (or a suggested prompt, or
 * type your own, also with `/` in the text), and the answer is written into the text itself, word by word,
 * in the place it belongs. Then Keep it or Undo it; Stop ends the writing early. There is no extra
 * window: the text is the preview.
 */
export function AiWriting({ editor }: { editor: PlateEditor }) {
  const t = useTranslations('ai');
  const te = useTranslations('errors');
  const status = useAiStatus();
  const [phase, setPhase] = useState<Phase>('idle');
  const [instruction, setInstruction] = useState('');
  const abort = useRef<AbortController | null>(null);
  const writer = useRef<ReturnType<typeof makeWriter> | null>(null);
  const prompt = useRef<HTMLInputElement>(null);
  const live = useRef<Controller>({ run: () => {}, ask: () => {} });

  const fail = (e: unknown) => {
    const kind = errorKind(e);
    toast.danger(
      serverMessage(e) ?? (kind === 'generic' ? t('unavailable') : te(kind)),
    );
  };

  const run = async (cmd: AiCommand) => {
    if (phase === 'writing') return;
    if (phase === 'review') writer.current?.done();
    const selection = editor.selection;
    const partial = !!selection && !editor.api.isCollapsed();
    const text = partial ? editor.api.string(selection) : '';
    const doc = cleanDoc(editor.children as Doc);
    const writing = cmd.action === 'write';
    // Rewriting needs something to work on; writing may start from nothing.
    if (!writing && (partial ? !text.trim() : isEmptyDoc(doc))) {
      toast.warning(t('nothingToWrite'));
      return;
    }
    const material = partial
      ? { text }
      : isEmptyDoc(doc)
        ? {}
        : { document: doc };
    const mode = partial ? 'range' : writing ? 'cursor' : 'whole';
    const w = makeWriter(editor, mode);
    writer.current = w;
    const ac = new AbortController();
    abort.current = ac;
    setPhase('writing');
    let received = false;
    try {
      const res = await streamAi<RewriteOut>(
        '/ai/text',
        { ...cmd, ...material },
        {
          signal: ac.signal,
          onText: (soFar) => {
            const nodes = markdownToDoc(soFar);
            if (!nodes || abort.current !== ac) return;
            received = true;
            w.write(cleanDoc(nodes as Doc));
          },
        },
      );
      if (abort.current !== ac) return;
      // The server's own, checked version replaces what was shown while writing.
      w.write(toDoc(res.document));
      setPhase('review');
    } catch (e) {
      if (ac.signal.aborted) return;
      // A failure takes back what was written so far.
      if (received) w.undo();
      else w.done();
      writer.current = null;
      setPhase('idle');
      fail(e);
    } finally {
      editor.tf.focus();
    }
  };

  const stop = () => {
    abort.current?.abort();
    abort.current = null;
    setPhase(writer.current ? 'review' : 'idle');
  };
  const keep = () => {
    writer.current?.done();
    writer.current = null;
    setPhase('idle');
    editor.tf.focus();
  };
  const undo = () => {
    writer.current?.undo();
    writer.current = null;
    setPhase('idle');
    editor.tf.focus();
  };
  const send = () => {
    const text = instruction.trim();
    if (!text) return;
    setInstruction('');
    setPhase('idle');
    void run({ action: 'write', instruction: text.slice(0, 500) });
  };

  // Lets the `/` menu start the same commands.
  useEffect(() => {
    live.current = {
      run,
      ask: () => setPhase((p) => (p === 'writing' ? p : 'ask')),
    };
  });
  useEffect(() => {
    controllers.set(editor, {
      run: (cmd) => live.current.run(cmd),
      ask: () => live.current.ask(),
    });
    return () => {
      controllers.delete(editor);
      abort.current?.abort();
    };
  }, [editor]);
  useEffect(() => {
    if (phase === 'ask') prompt.current?.focus();
  }, [phase]);

  if (!status) return null;

  const choose = (choice: string) => {
    if (choice === 'ask') return setPhase('ask');
    if (choice.startsWith('prompt:'))
      return void run({
        action: 'write',
        instruction: t(`promptText.${choice.slice(7)}`),
      });
    const [action, language] = choice.split(':');
    void run({ action, language });
  };

  return (
    // The bar cancels `mousedown` to keep the editor's focus: the controls here must not reach it.
    <span
      role="presentation"
      onMouseDown={(e) => {
        if (!(e.target instanceof HTMLInputElement)) e.stopPropagation();
      }}
      className="contents"
    >
      {phase === 'writing' && (
        <span
          className="flex items-center gap-2 px-1 text-sm text-muted"
          data-testid="ai-writing-status"
          aria-live="polite"
        >
          <Spinner size="sm" />
          {t('writingNow')}
          <Button
            size="sm"
            variant="tertiary"
            onPress={stop}
            data-testid="ai-stop"
          >
            {t('stop')}
          </Button>
        </span>
      )}
      {phase === 'review' && (
        <span className="flex items-center gap-1 px-1" data-testid="ai-review">
          <Sparkles size={14} aria-hidden className="text-accent" />
          <Button
            size="sm"
            variant="primary"
            onPress={keep}
            data-testid="ai-keep"
          >
            {t('keep')}
          </Button>
          <Button
            size="sm"
            variant="tertiary"
            onPress={undo}
            data-testid="ai-undo"
          >
            {t('undo')}
          </Button>
        </span>
      )}
      {phase === 'ask' && (
        <span className="flex items-center gap-1 px-1">
          <Sparkles size={14} aria-hidden className="text-accent" />
          <input
            ref={prompt}
            value={instruction}
            maxLength={500}
            aria-label={t('askPlaceholder')}
            placeholder={t('askPlaceholder')}
            data-testid="ai-prompt"
            onChange={(e) => setInstruction(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                send();
              } else if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                setPhase('idle');
                editor.tf.focus();
              }
            }}
            className="h-8 w-64 rounded-sm bg-transparent px-2 text-sm text-foreground placeholder:text-muted focus:outline-none"
          />
        </span>
      )}
      {(phase === 'idle' || phase === 'ask') && (
        // A button, so the toolbar shows the group (it hides groups without one).
        <Dropdown>
          <Dropdown.Trigger
            className={`${buttonVariants({ variant: 'tertiary', size: 'sm' })} inline-flex items-center gap-1.5 whitespace-nowrap`}
            aria-label={t('writing')}
            data-testid="ai-writing"
          >
            <Sparkles size={14} aria-hidden />
            {t('writing')}
          </Dropdown.Trigger>
          <Dropdown.Popover>
            <Dropdown.Menu
              aria-label={t('writing')}
              onAction={(k) => choose(String(k))}
            >
              <Dropdown.Item id="ask" textValue={t('askAi')}>
                {t('askAi')}
              </Dropdown.Item>
              {PROMPTS.map((p) => (
                <Dropdown.Item
                  key={p}
                  id={`prompt:${p}`}
                  textValue={t(`prompt.${p}`)}
                >
                  {t(`prompt.${p}`)}
                </Dropdown.Item>
              ))}
              {ACTIONS.map((a) => (
                <Dropdown.Item key={a} id={a} textValue={t(`rewrite.${a}`)}>
                  {t(`rewrite.${a}`)}
                </Dropdown.Item>
              ))}
              {status.languages.length > 0 && (
                <Dropdown.SubmenuTrigger>
                  <Dropdown.Item id="translate" textValue={t('translate')}>
                    {t('translate')}
                    <Dropdown.SubmenuIndicator />
                  </Dropdown.Item>
                  <Dropdown.Popover>
                    <Dropdown.Menu
                      aria-label={t('translate')}
                      onAction={(k) => choose(`translate:${String(k)}`)}
                    >
                      {status.languages.map((l) => (
                        <Dropdown.Item
                          key={l.code}
                          id={l.code}
                          textValue={l.name}
                        >
                          {l.name}
                        </Dropdown.Item>
                      ))}
                    </Dropdown.Menu>
                  </Dropdown.Popover>
                </Dropdown.SubmenuTrigger>
              )}
            </Dropdown.Menu>
          </Dropdown.Popover>
        </Dropdown>
      )}
      <span aria-hidden className="mx-1 h-5 w-px bg-border" />
    </span>
  );
}
