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
  Quote,
  Shapes,
  Square,
  Table,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import { type TComboboxInputElement, KEYS } from 'platejs';
import { PlateElement } from 'platejs/react';

import {
  insertBlock,
  insertCallout,
  insertInlineElement,
} from '@/components/editor/transforms';
import { useMedia } from '@/components/editor/media';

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
  keywords?: string[];
  onSelect: (editor: PlateEditor) => void;
};

function useGroups(): { group: string; items: Item[] }[] {
  const t = useTranslations('editor');
  const media = useMedia();
  const block = (value: string) => (editor: PlateEditor) =>
    insertBlock(editor, value, { upsert: true });
  return [
    {
      group: t('slash.basic'),
      items: [
        { icon: <PilcrowIcon />, value: KEYS.p, label: t('paragraph'), keywords: ['text', 'paragraph', 'absatz'], onSelect: block(KEYS.p) },
        { icon: <Heading1Icon />, value: KEYS.h1, label: t('heading1'), keywords: ['h1', 'title', 'titel'], onSelect: block(KEYS.h1) },
        { icon: <Heading2Icon />, value: KEYS.h2, label: t('heading2'), keywords: ['h2'], onSelect: block(KEYS.h2) },
        { icon: <Heading3Icon />, value: KEYS.h3, label: t('heading3'), keywords: ['h3'], onSelect: block(KEYS.h3) },
        { icon: <ListIcon />, value: KEYS.ul, label: t('bulletList'), keywords: ['ul', 'list', 'liste', '-'], onSelect: block(KEYS.ul) },
        { icon: <ListOrdered />, value: KEYS.ol, label: t('orderedList'), keywords: ['ol', 'numbered', 'nummeriert', '1'], onSelect: block(KEYS.ol) },
        { icon: <Square />, value: KEYS.listTodo, label: t('taskList'), keywords: ['todo', 'task', 'aufgabe', 'checkbox', '[]'], onSelect: block(KEYS.listTodo) },
        { icon: <ChevronRightIcon />, value: KEYS.toggle, label: t('toggle'), keywords: ['expand', 'collapse', 'aufklappen'], onSelect: block(KEYS.toggle) },
        { icon: <Quote />, value: KEYS.blockquote, label: t('quote'), keywords: ['blockquote', 'zitat', '>'], onSelect: block(KEYS.blockquote) },
        { icon: <Code2 />, value: KEYS.codeBlock, label: t('codeBlock'), keywords: ['code', '```'], onSelect: block(KEYS.codeBlock) },
        { icon: <Table />, value: KEYS.table, label: t('table'), keywords: ['table', 'tabelle'], onSelect: block(KEYS.table) },
        { icon: <MinusIcon />, value: KEYS.hr, label: t('divider'), keywords: ['hr', 'divider', 'trenner', '---'], onSelect: block(KEYS.hr) },
        ...(media.diagrams
          ? [{ icon: <Shapes />, value: 'drawio', label: t('diagram'), keywords: ['drawio', 'draw.io', 'diagram', 'diagramm', 'flowchart', 'skizze'], onSelect: () => media.openDiagram() }]
          : []),
      ],
    },
    {
      group: t('slash.callouts'),
      items: CALLOUT_VARIANTS.map((variant) => {
        const Icon = calloutStyle[variant].icon;
        return {
          icon: <Icon />,
          value: `callout_${variant}`,
          label: t(`callout.${variant}`),
          keywords: ['callout', 'panel', variant],
          onSelect: (editor: PlateEditor) => insertCallout(editor, variant),
        };
      }),
    },
    {
      group: t('slash.inline'),
      items: [
        { icon: <CalendarIcon />, value: KEYS.date, label: t('date'), keywords: ['date', 'datum', 'time'], onSelect: (editor) => insertInlineElement(editor, KEYS.date) },
      ],
    },
  ];
}

/** The `/` menu: insert a block, a callout or a date where the cursor is. */
export function SlashInputElement(
  props: PlateElementProps<TComboboxInputElement>
) {
  const { editor, element } = props;
  const t = useTranslations('editor');
  const groups = useGroups();

  return (
    <PlateElement {...props} as="span">
      <InlineCombobox element={element} trigger="/">
        <InlineComboboxInput />

        <InlineComboboxContent data-testid="slash-menu">
          <InlineComboboxEmpty>{t('noResults')}</InlineComboboxEmpty>

          {groups.map(({ group, items }) => (
            <InlineComboboxGroup key={group}>
              <InlineComboboxGroupLabel>{group}</InlineComboboxGroupLabel>

              {items.map(({ icon, keywords, label, value, onSelect }) => (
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
                      if (document.activeElement === editor.api.toDOMNode(editor)) return;
                      editor.tf.blur();
                      editor.tf.focus();
                    });
                  }}
                  label={label}
                  group={group}
                  keywords={keywords}
                  data-testid={`slash-${value}`}
                >
                  <div className="mr-2 text-pl-muted-foreground [&_svg]:size-4">
                    {icon}
                  </div>
                  {label}
                </InlineComboboxItem>
              ))}
            </InlineComboboxGroup>
          ))}
        </InlineComboboxContent>
      </InlineCombobox>

      {props.children}
    </PlateElement>
  );
}
