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
import {
  diagramFromText,
  rateAiAnswer,
  suggestPrompts,
} from '../../api/generated/ai/ai';
import type { RewriteOut } from '../../api/generated/model';
import { drawioXml } from '../../lib/diagram';
import { useMedia } from '../editor/media';
import { body, errorKind, serverMessage } from '../../lib/api';
import { cleanDoc, isEmptyDoc, toDoc, type Doc } from '../../lib/rich';
import { markdownToDoc } from '../editor/markdown';

/** The tone submenu: the id is the server's action, the key the label under `ai.editor`. */
const TONE = [
  ['professional', 'professional'],
  ['friendly', 'friendly'],
  ['shorten', 'shorter'],
  ['expand', 'longer'],
  ['fix_spelling', 'spelling'],
] as const;

/** What the "Generate" submenu holds, by where the editor is: an issue, a wiki page or a comment. */
const GENERATE = {
  issue: [
    'user_story',
    'acceptance',
    'subtasks',
    'test_cases',
    'edge_cases',
    'bug_report',
    'summarize',
    'simple',
  ],
  page: [
    'summarize',
    'status_update',
    'release_notes',
    'meeting_actions',
    'simple',
  ],
  comment: [],
} as const;

export type AiKind = keyof typeof GENERATE;

/** Ready-made use cases: each is a template of the server (shape of the answer and an example). */
export const PROMPTS = [
  'continue',
  'summarize',
  'user_story',
  'acceptance',
  'subtasks',
  'edge_cases',
  'test_cases',
  'bug_report',
  'release_notes',
  'status_update',
  'meeting_actions',
  'simple',
] as const;

export type AiCommand = {
  /** `improve`, `translate` ... or `write` (do what `instruction` says). */
  action: string;
  language?: string;
  instruction?: string;
  /** One of `PROMPTS`: works on the text, in the shape that use case needs. */
  template?: string;
};

type Controller = {
  run: (cmd: AiCommand) => void;
  ask: (mode?: AskMode) => void;
};
type AskMode = 'text' | 'diagram';
const controllers = new WeakMap<object, Controller>();
const named = new Map<string, PlateEditor>();

/** Starts an AI command in an editor from outside its toolbar (the `/` menu). */
export const aiEditor = {
  run: (editor: PlateEditor, cmd: AiCommand) =>
    controllers.get(editor)?.run(cmd),
  ask: (editor: PlateEditor, mode?: AskMode) =>
    controllers.get(editor)?.ask(mode),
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
export function AiWriting({
  editor,
  kind = 'issue',
}: {
  editor: PlateEditor;
  /** Where the editor is: an issue, a wiki page or a comment; it decides what the menu offers. */
  kind?: AiKind;
}) {
  const t = useTranslations('ai');
  const te = useTranslations('errors');
  const status = useAiStatus();
  const media = useMedia();
  const [phase, setPhase] = useState<Phase>('idle');
  const [askMode, setAskMode] = useState<AskMode>('text');
  const [drawing, setDrawing] = useState(false);
  const [instruction, setInstruction] = useState('');
  const abort = useRef<AbortController | null>(null);
  const drawAbort = useRef<AbortController | null>(null);
  // Ideas from the model for this very text, asked for when the menu opens (once per text).
  const [ideas, setIdeas] = useState<string[]>([]);
  const [ideasBusy, setIdeasBusy] = useState(false);
  const ideasFor = useRef('');
  const ideasAbort = useRef<AbortController | null>(null);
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
    const writing = cmd.action === 'write' && !cmd.template;
    // Rewriting and the templates need something to work on; free writing may start from nothing.
    if (!writing && (partial ? !text.trim() : isEmptyDoc(doc))) {
      toast.warning(t('nothingToWrite'));
      return;
    }
    const material = partial
      ? { text }
      : isEmptyDoc(doc)
        ? {}
        : { document: doc };
    const mode = cmd.template
      ? 'cursor'
      : partial
        ? 'range'
        : writing
          ? 'cursor'
          : 'whole';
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
    if (writer.current) void rateAiAnswer({ kept: true }).catch(() => {});
    writer.current?.done();
    writer.current = null;
    setPhase('idle');
    editor.tf.focus();
  };
  const undo = () => {
    if (writer.current) void rateAiAnswer({ kept: false }).catch(() => {});
    writer.current?.undo();
    writer.current = null;
    setPhase('idle');
    editor.tf.focus();
  };
  /** A diagram from words: the server draws it as nodes and links, draw.io opens with it. */
  const draw = async (description: string) => {
    const text = description.trim().slice(0, 1000);
    if (!text) return;
    const ac = new AbortController();
    drawAbort.current = ac;
    setDrawing(true);
    try {
      const res = body(
        await diagramFromText({ description: text }, { signal: ac.signal }),
      );
      if (ac.signal.aborted) return;
      if (!res) throw new Error('empty');
      media.openDiagram({ xml: drawioXml(res) });
    } catch (e) {
      if (!ac.signal.aborted) fail(e);
    } finally {
      if (drawAbort.current === ac) drawAbort.current = null;
      setDrawing(false);
    }
  };
  const send = () => {
    const text = instruction.trim();
    if (!text) return;
    setInstruction('');
    setPhase('idle');
    if (askMode === 'diagram') return void draw(text);
    void run({ action: 'write', instruction: text.slice(0, 500) });
  };
  /** The diagram entry: the selected text is the description; without one, ask for it. */
  const diagramFromSelection = () => {
    const sel = editor.selection;
    const text =
      sel && !editor.api.isCollapsed() ? editor.api.string(sel).trim() : '';
    if (text) return void draw(text);
    setAskMode('diagram');
    setPhase('ask');
  };

  // Lets the `/` menu start the same commands.
  useEffect(() => {
    live.current = {
      run,
      ask: (mode = 'text') => {
        if (mode === 'diagram') return diagramFromSelection();
        setAskMode('text');
        setPhase((p) => (p === 'writing' ? p : 'ask'));
      },
    };
  });
  useEffect(() => {
    controllers.set(editor, {
      run: (cmd) => live.current.run(cmd),
      ask: (mode) => live.current.ask(mode),
    });
    return () => {
      controllers.delete(editor);
      abort.current?.abort();
      drawAbort.current?.abort();
    };
  }, [editor]);
  useEffect(() => {
    if (phase === 'ask') prompt.current?.focus();
  }, [phase]);

  if (!status) return null;

  const loadIdeas = (open: boolean) => {
    if (!open) return;
    const sel = editor.selection;
    const text = (
      sel && !editor.api.isCollapsed()
        ? editor.api.string(sel)
        : editor.api.string([])
    ).trim();
    if (text.length < 20 || text === ideasFor.current) return;
    ideasFor.current = text;
    ideasAbort.current?.abort();
    const ac = new AbortController();
    ideasAbort.current = ac;
    setIdeas([]);
    setIdeasBusy(true);
    suggestPrompts({ text: text.slice(0, 6000), kind }, { signal: ac.signal })
      .then((r) => {
        if (!ac.signal.aborted) setIdeas(body(r)?.prompts ?? []);
      })
      .catch(() => {
        // The fixed entries stay; a failed idea list is not worth an error.
        if (!ac.signal.aborted) ideasFor.current = '';
      })
      .finally(() => {
        if (!ac.signal.aborted) setIdeasBusy(false);
      });
  };

  const choose = (choice: string) => {
    if (choice.startsWith('idea:')) {
      const idea = ideas[Number(choice.slice(5))];
      return idea
        ? void run({ action: 'write', instruction: idea })
        : undefined;
    }
    if (choice === 'ask') {
      setAskMode('text');
      return setPhase('ask');
    }
    if (choice === 'diagram') return diagramFromSelection();
    if (choice.startsWith('prompt:'))
      return void run({ action: 'write', template: choice.slice(7) });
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
      {drawing && (
        <span
          className="flex items-center gap-2 px-1 text-sm text-muted"
          data-testid="ai-drawing-status"
          aria-live="polite"
        >
          <Spinner size="sm" />
          {t('drawing')}
          {/* A button, too: the toolbar hides a group that has none, and the wait must be seen. */}
          <Button
            size="sm"
            variant="tertiary"
            onPress={() => drawAbort.current?.abort()}
            data-testid="ai-drawing-stop"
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
            aria-label={
              askMode === 'diagram'
                ? t('diagramPlaceholder')
                : t('askPlaceholder')
            }
            placeholder={
              askMode === 'diagram'
                ? t('diagramPlaceholder')
                : t('askPlaceholder')
            }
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
      {(phase === 'idle' || phase === 'ask') && !drawing && (
        // A button, so the toolbar shows the group (it hides groups without one).
        <Dropdown onOpenChange={loadIdeas}>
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
              {ideasBusy ? (
                <Dropdown.Item
                  id="ideas-busy"
                  isDisabled
                  textValue={t('thinking')}
                >
                  <Spinner size="sm" /> {t('thinking')}
                </Dropdown.Item>
              ) : null}
              {ideas.map((idea, i) => (
                <Dropdown.Item key={idea} id={`idea:${i}`} textValue={idea}>
                  <Sparkles size={14} aria-hidden className="text-accent" />
                  {idea}
                </Dropdown.Item>
              ))}
              {kind !== 'comment' ? (
                <Dropdown.Item
                  id="prompt:continue"
                  textValue={t('prompt.continue')}
                >
                  {t('prompt.continue')}
                </Dropdown.Item>
              ) : null}
              <Dropdown.Item id="improve" textValue={t('editor.improve')}>
                {t('editor.improve')}
              </Dropdown.Item>
              <Dropdown.SubmenuTrigger>
                <Dropdown.Item id="tone" textValue={t('editor.tone')}>
                  {t('editor.tone')}
                  <Dropdown.SubmenuIndicator />
                </Dropdown.Item>
                <Dropdown.Popover>
                  <Dropdown.Menu
                    aria-label={t('editor.tone')}
                    onAction={(k) => choose(String(k))}
                  >
                    {TONE.map(([id, key]) => (
                      <Dropdown.Item
                        key={id}
                        id={id}
                        textValue={t(`editor.${key}`)}
                      >
                        {t(`editor.${key}`)}
                      </Dropdown.Item>
                    ))}
                  </Dropdown.Menu>
                </Dropdown.Popover>
              </Dropdown.SubmenuTrigger>
              {status.languages.length > 0 && (
                <Dropdown.SubmenuTrigger>
                  <Dropdown.Item
                    id="translate"
                    textValue={t('editor.translate')}
                  >
                    {t('editor.translate')}
                    <Dropdown.SubmenuIndicator />
                  </Dropdown.Item>
                  <Dropdown.Popover>
                    <Dropdown.Menu
                      aria-label={t('editor.translate')}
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
              {GENERATE[kind].length > 0 && (
                <Dropdown.SubmenuTrigger>
                  <Dropdown.Item id="generate" textValue={t('editor.generate')}>
                    {t('editor.generate')}
                    <Dropdown.SubmenuIndicator />
                  </Dropdown.Item>
                  <Dropdown.Popover>
                    <Dropdown.Menu
                      aria-label={t('editor.generate')}
                      onAction={(k) => choose(String(k))}
                    >
                      {GENERATE[kind].map((p) => (
                        <Dropdown.Item
                          key={p}
                          id={`prompt:${p}`}
                          textValue={t(`prompt.${p}`)}
                        >
                          {t(`prompt.${p}`)}
                        </Dropdown.Item>
                      ))}
                    </Dropdown.Menu>
                  </Dropdown.Popover>
                </Dropdown.SubmenuTrigger>
              )}
              {media.diagrams && kind !== 'comment' ? (
                <Dropdown.Item id="diagram" textValue={t('drawDiagram')}>
                  {t('drawDiagram')}
                </Dropdown.Item>
              ) : null}
            </Dropdown.Menu>
          </Dropdown.Popover>
        </Dropdown>
      )}
      <span aria-hidden className="mx-1 h-5 w-px bg-border" />
    </span>
  );
}
