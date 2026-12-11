'use client';

import * as React from 'react';

import { ListStyleType, someList, toggleList } from '@platejs/list';
import {
  useIndentTodoToolBarButton,
  useIndentTodoToolBarButtonState,
} from '@platejs/list/react';
import { List, ListOrdered, ListTodoIcon } from 'lucide-react';
import { useTranslations } from 'next-intl';
import { useEditorRef, useEditorSelector } from 'platejs/react';

import { ToolbarButton } from './toolbar';

const BULLETS = [
  ListStyleType.Disc,
  ListStyleType.Circle,
  ListStyleType.Square,
];
const NUMBERS = [
  ListStyleType.Decimal,
  ListStyleType.LowerAlpha,
  ListStyleType.UpperAlpha,
  ListStyleType.LowerRoman,
  ListStyleType.UpperRoman,
];

/** Bullets on/off for the selected blocks; deeper levels pick their bullet themselves. */
export function BulletedListToolbarButton() {
  const t = useTranslations('editor');
  const editor = useEditorRef();
  const pressed = useEditorSelector((e) => someList(e, BULLETS), []);
  return (
    <ToolbarButton
      tooltip={t('bulletList')}
      pressed={pressed}
      data-testid="rich-bullet-list"
      onClick={() => toggleList(editor, { listStyleType: ListStyleType.Disc })}
    >
      <List />
    </ToolbarButton>
  );
}

export function NumberedListToolbarButton() {
  const t = useTranslations('editor');
  const editor = useEditorRef();
  const pressed = useEditorSelector((e) => someList(e, NUMBERS), []);
  return (
    <ToolbarButton
      tooltip={t('orderedList')}
      pressed={pressed}
      data-testid="rich-ordered-list"
      onClick={() =>
        toggleList(editor, { listStyleType: ListStyleType.Decimal })
      }
    >
      <ListOrdered />
    </ToolbarButton>
  );
}

export function TodoListToolbarButton(
  props: React.ComponentProps<typeof ToolbarButton>,
) {
  const t = useTranslations('editor');
  const state = useIndentTodoToolBarButtonState({ nodeType: 'todo' });
  const { props: buttonProps } = useIndentTodoToolBarButton(state);

  return (
    <ToolbarButton
      {...props}
      {...buttonProps}
      tooltip={t('taskList')}
      data-testid="rich-task-list"
    >
      <ListTodoIcon />
    </ToolbarButton>
  );
}
