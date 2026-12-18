'use client';

import * as React from 'react';

import type { PlateEditor, PlateElementProps } from 'platejs/react';

import {
  CalendarIcon,
  ChevronRightIcon,
  Code2,
  Heading1Icon,
  Heading2Icon,
  Heading3Icon,
  ListIcon,
  ListOrdered,
  MinusIcon,
  PilcrowIcon,
  SquareKanban,
  Table2,
  Columns2,
  Columns3,
  Columns4,
  LayoutPanelLeft,
  ListTree,
  Network,
  Tag,
  Quote,
  Shapes,
  Sparkles,
  Square,
  Table,
} from 'lucide-react';
import { insertColumnGroup } from '@platejs/layout';
import { useTranslations } from 'next-intl';
import { type TComboboxInputElement, KEYS } from 'platejs';
import { PlateElement } from 'platejs/react';

import {
  insertBlock,
  insertCallout,
  insertInlineElement,
} from '@/components/editor/transforms';
import { useMedia } from '@/components/editor/media';
import { aiEditor, PROMPTS } from '@/components/rich/ai-writing';
import { useAiStatus } from '@/lib/ai';
import { useWikiSpace } from '@/components/wiki/properties-report';

import { CALLOUT_VARIANTS, calloutStyle } from './callout-node';
import {
  InlineCombobox,
  InlineComboboxContent,
  InlineComboboxEmpty,
  InlineComboboxGroup,
  InlineComboboxGroupLabel,
  InlineComboboxInput,
  InlineComboboxItem,
} from './inline-combobox';

type Item = {
  icon: React.ReactNode;
  value: string;
  label: string;
  description?: string;
  keywords?: string[];
  onSelect: (editor: PlateEditor) => void;
};

function useGroups(): { group: string; items: Item[] }[] {
  const t = useTranslations('editor');
  const media = useMedia();
  const wiki = useWikiSpace();
  const ta = useTranslations('ai');
  const ai = useAiStatus();
  const block = (value: string) => (editor: PlateEditor) =>
    insertBlock(editor, value, { upsert: true });
  // `/ai`: the AI writes into the text itself, as in Atlassian's editor. Only while a model is set.
  const later = (fn: () => void) => setTimeout(fn, 0);
  const aiGroup = ai
    ? [
        {
          group: ta('writing'),
          items: [
            {
              icon: <Sparkles />,
              value: 'ai_ask',
              label: ta('askAi'),
              description: ta('askPlaceholder'),
              keywords: ['ai', 'ki', 'rovo', 'ask', 'write', 'schreiben'],
              onSelect: (editor: PlateEditor) =>
                later(() => aiEditor.ask(editor)),
            },
            ...PROMPTS.map((p) => ({
              icon: <Sparkles />,
              value: `ai_${p}`,
              label: ta(`prompt.${p}`),
              keywords: ['ai', 'ki', 'rovo', p],
              onSelect: (editor: PlateEditor) =>
                later(() =>
                  aiEditor.run(editor, { action: 'write', template: p }),
                ),
            })),
            ...(media.diagrams
              ? [
                  {
                    icon: <Shapes />,
                    value: 'ai_diagram',
                    label: ta('drawDiagram'),
                    description: ta('diagramPlaceholder'),
                    keywords: [
                      'ai',
                      'ki',
                      'diagram',
                      'diagramm',
                      'drawio',
                      'flowchart',
                    ],
                    onSelect: (editor: PlateEditor) =>
                      later(() => aiEditor.ask(editor, 'diagram')),
                  },
                ]
              : []),
          ],
        },
      ]
    : [];
  return [
    ...aiGroup,
    {
      group: t('slash.basic'),
      items: [
        {
          icon: <PilcrowIcon />,
          value: KEYS.p,
          description: t('slashDesc.p'),
          label: t('paragraph'),
          keywords: ['text', 'paragraph', 'absatz'],
          onSelect: block(KEYS.p),
        },
        {
          icon: <Heading1Icon />,
          value: KEYS.h1,
          description: t('slashDesc.h1'),
          label: t('heading1'),
          keywords: ['h1', 'title', 'titel'],
          onSelect: block(KEYS.h1),
        },
        {
          icon: <Heading2Icon />,
          value: KEYS.h2,
          description: t('slashDesc.h2'),
          label: t('heading2'),
          keywords: ['h2'],
          onSelect: block(KEYS.h2),
        },
        {
          icon: <Heading3Icon />,
          value: KEYS.h3,
          description: t('slashDesc.h3'),
          label: t('heading3'),
          keywords: ['h3'],
          onSelect: block(KEYS.h3),
        },
        {
          icon: <ListIcon />,
          value: KEYS.ul,
          description: t('slashDesc.ul'),
          label: t('bulletList'),
          keywords: ['ul', 'list', 'liste', '-'],
          onSelect: block(KEYS.ul),
        },
        {
          icon: <ListOrdered />,
          value: KEYS.ol,
          description: t('slashDesc.ol'),
          label: t('orderedList'),
          keywords: ['ol', 'numbered', 'nummeriert', '1'],
          onSelect: block(KEYS.ol),
        },
        {
          icon: <Square />,
          value: KEYS.listTodo,
          description: t('slashDesc.todo'),
          label: t('taskList'),
          keywords: ['todo', 'task', 'aufgabe', 'checkbox', '[]'],
          onSelect: block(KEYS.listTodo),
        },
        {
          icon: <ChevronRightIcon />,
          value: KEYS.toggle,
          description: t('slashDesc.toggle'),
          label: t('toggle'),
          keywords: ['expand', 'collapse', 'aufklappen'],
          onSelect: block(KEYS.toggle),
        },
        {
          icon: <Quote />,
          value: KEYS.blockquote,
          description: t('slashDesc.quote'),
          label: t('quote'),
          keywords: ['blockquote', 'zitat', '>'],
          onSelect: block(KEYS.blockquote),
        },
        {
          icon: <Code2 />,
          value: KEYS.codeBlock,
          description: t('slashDesc.code'),
          label: t('codeBlock'),
          keywords: ['code', '```'],
          onSelect: block(KEYS.codeBlock),
        },
        {
          icon: <Table />,
          value: KEYS.table,
          description: t('slashDesc.table'),
          label: t('table'),
          keywords: ['table', 'tabelle'],
          onSelect: block(KEYS.table),
        },
        {
          icon: <MinusIcon />,
          value: KEYS.hr,
          description: t('slashDesc.hr'),
          label: t('divider'),
          keywords: ['hr', 'divider', 'trenner', '---'],
          onSelect: block(KEYS.hr),
        },
        ...(media.diagrams
          ? [
              {
                icon: <Shapes />,
                value: 'drawio',
                description: t('slashDesc.drawio'),
                label: t('diagram'),
                keywords: [
                  'drawio',
                  'draw.io',
                  'diagram',
                  'diagramm',
                  'flowchart',
                  'skizze',
                ],
                onSelect: () => media.openDiagram(),
              },
            ]
          : []),
        {
          icon: <ListTree />,
          value: 'toc',
          description: t('slashDesc.toc'),
          label: t('toc'),
          keywords: ['toc', 'contents', 'inhaltsverzeichnis', 'outline'],
          onSelect: (editor: PlateEditor) =>
            editor.tf.insertNodes({
              type: 'toc',
              children: [{ text: '' }],
            }),
        },
        ...[2, 3, 4, 5].map((n) => ({
          icon:
            n === 2 ? (
              <Columns2 />
            ) : n === 3 ? (
              <Columns3 />
            ) : n === 4 ? (
              <Columns4 />
            ) : (
              <LayoutPanelLeft />
            ),
          value: `columns_${n}`,
          description: t('slashDesc.columns'),
          label: t('columns', { count: n }),
          keywords: ['columns', 'spalten', 'layout', String(n)],
          onSelect: (editor: PlateEditor) =>
            insertColumnGroup(editor, { columns: n, select: true }),
        })),
        {
          icon: <Network />,
          value: 'child_pages',
          description: t('slashDesc.childPages'),
          label: t('childPages'),
          keywords: ['children', 'child', 'unterseiten', 'seiten', 'subpages'],
          onSelect: (editor: PlateEditor) =>
            editor.tf.insertNodes({
              type: 'child_pages',
              children: [{ text: '' }],
            }),
        },
        {
          icon: <SquareKanban />,
          value: 'issue_embed',
          description: t('slashDesc.issueEmbed'),
          label: t('issueEmbed'),
          keywords: ['issue', 'jira', 'ticket', 'vorgang', 'karte'],
          onSelect: (editor: PlateEditor) =>
            editor.tf.insertNodes({
              type: 'issue_embed',
              issueKey: '',
              children: [{ text: '' }],
            }),
        },
        ...(wiki
          ? [
              {
                icon: <Table2 />,
                value: 'properties_report',
                description: t('slashDesc.propertiesReport'),
                label: t('propertiesReport'),
                keywords: [
                  'report',
                  'bericht',
                  'properties',
                  'eigenschaften',
                  'label',
                ],
                onSelect: (editor: PlateEditor) =>
                  editor.tf.insertNodes({
                    type: 'properties_report',
                    label: '',
                    children: [{ text: '' }],
                  }),
              },
            ]
          : []),
      ],
    },
    {
      group: t('slash.callouts'),
      items: CALLOUT_VARIANTS.map((variant) => {
        const { icon: Icon, iconClass } = calloutStyle[variant];
        return {
          icon: <Icon className={iconClass} />,
          value: `callout_${variant}`,
          label: t(`callout.${variant}`),
          description: t('slashDesc.callout'),
          keywords: ['callout', 'panel', variant],
          onSelect: (editor: PlateEditor) => insertCallout(editor, variant),
        };
      }),
    },
    {
      group: t('slash.inline'),
      items: [
        {
          icon: <CalendarIcon />,
          value: KEYS.date,
          description: t('slashDesc.date'),
          label: t('date'),
          keywords: ['date', 'datum', 'time'],
          onSelect: (editor) => insertInlineElement(editor, KEYS.date),
        },
        {
          icon: <Tag />,
          value: 'status',
          description: t('slashDesc.status'),
          label: t('status.label'),
          keywords: ['status', 'lozenge', 'label', 'tag'],
          onSelect: (editor) =>
            editor.tf.insertNodes({
              type: 'status',
              label: t('status.placeholder').toUpperCase(),
              color: 'blue',
              children: [{ text: '' }],
            }),
        },
      ],
    },
  ];
}

/** The `/` menu: insert a block, a callout or a date where the cursor is. */
export function SlashInputElement(
  props: PlateElementProps<TComboboxInputElement>,
) {
  const { editor, element } = props;
  const t = useTranslations('editor');
  const groups = useGroups();

  return (
    <PlateElement {...props} as="span">
      <InlineCombobox element={element} trigger="/">
        <InlineComboboxInput />

        <InlineComboboxContent className="pb-0" data-testid="slash-menu">
          <InlineComboboxEmpty>{t('noResults')}</InlineComboboxEmpty>

          {groups.map(({ group, items }) => (
            <InlineComboboxGroup key={group}>
              <InlineComboboxGroupLabel>{group}</InlineComboboxGroupLabel>

              {items.map(
                ({ icon, keywords, label, description, value, onSelect }) => (
                  <InlineComboboxItem
                    key={value}
                    value={value}
                    onClick={() => {
                      onSelect(editor);
                      // Inserting a block can take away the line the caret was on, and the focus
                      // with it once the menu's input is gone: give it back after that, so typing
                      // goes on in the new block.
                      // (Slate still believes it has the focus, so it is told otherwise first.)
                      requestAnimationFrame(() => {
                        if (
                          document.activeElement ===
                          editor.api.toDOMNode(editor)
                        )
                          return;
                        editor.tf.blur();
                        editor.tf.focus();
                      });
                    }}
                    label={label}
                    group={group}
                    keywords={keywords}
                    data-testid={`slash-${value}`}
                  >
                    <span className="ed-tile" aria-hidden>
                      {icon}
                    </span>
                    <span className="ed-item-text">
                      <span className="ed-item-title">{label}</span>
                      {description && (
                        <span className="ed-item-desc">{description}</span>
                      )}
                    </span>
                  </InlineComboboxItem>
                ),
              )}
            </InlineComboboxGroup>
          ))}
          <div
            className="ed-menu-footer sticky bottom-0 z-10 -mx-1.5 mt-1 bg-overlay"
            aria-hidden
          >
            <span>
              <kbd className="ed-kbd">↑</kbd>
              <kbd className="ed-kbd">↓</kbd>
              {t('slash.navigate')}
            </span>
            <span>
              <kbd className="ed-kbd">↵</kbd>
              {t('slash.select')}
            </span>
            <span>
              <kbd className="ed-kbd">esc</kbd>
              {t('slash.close')}
            </span>
          </div>
        </InlineComboboxContent>
      </InlineCombobox>

      {props.children}
    </PlateElement>
  );
}
