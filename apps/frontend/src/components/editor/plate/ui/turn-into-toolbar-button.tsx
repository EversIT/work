'use client';

import * as React from 'react';

import type { DropdownMenuProps } from '@radix-ui/react-dropdown-menu';
import type { TElement } from 'platejs';

import { DropdownMenuItemIndicator } from '@radix-ui/react-dropdown-menu';
import {
  CheckIcon,
  ChevronRightIcon,
  FileCodeIcon,
  Heading1Icon,
  Heading2Icon,
  Heading3Icon,
  ListIcon,
  ListOrderedIcon,
  PilcrowIcon,
  QuoteIcon,
  SquareIcon,
} from 'lucide-react';
import { useTranslations } from 'next-intl';
import { KEYS } from 'platejs';
import { useEditorRef, useSelectionFragmentProp } from 'platejs/react';

import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from '@/components/editor/plate/base/dropdown-menu';
import {
  getBlockType,
  setBlockType,
} from '@/components/editor/transforms';

import { ToolbarButton, ToolbarMenuGroup } from './toolbar';

/** The kinds of block the selection can become; labels from the `editor` messages. */
function useTurnIntoItems() {
  const t = useTranslations('editor');
  return [
    { icon: <PilcrowIcon />, label: t('paragraph'), value: KEYS.p },
    { icon: <Heading1Icon />, label: t('heading1'), value: 'h1' },
    { icon: <Heading2Icon />, label: t('heading2'), value: 'h2' },
    { icon: <Heading3Icon />, label: t('heading3'), value: 'h3' },
    { icon: <ListIcon />, label: t('bulletList'), value: KEYS.ul },
    { icon: <ListOrderedIcon />, label: t('orderedList'), value: KEYS.ol },
    { icon: <SquareIcon />, label: t('taskList'), value: KEYS.listTodo },
    { icon: <ChevronRightIcon />, label: t('toggle'), value: KEYS.toggle },
    { icon: <FileCodeIcon />, label: t('codeBlock'), value: KEYS.codeBlock },
    { icon: <QuoteIcon />, label: t('quote'), value: KEYS.blockquote },
  ];
}

export function TurnIntoToolbarButton(props: DropdownMenuProps) {
  const t = useTranslations('editor');
  const turnIntoItems = useTurnIntoItems();
  const editor = useEditorRef();
  const [open, setOpen] = React.useState(false);

  const value = useSelectionFragmentProp({
    defaultValue: KEYS.p,
    getProp: (node) => getBlockType(node as TElement),
  });
  const selectedItem = React.useMemo(
    () =>
      turnIntoItems.find((item) => item.value === (value ?? KEYS.p)) ??
      turnIntoItems[0],
    [value, turnIntoItems]
  );

  return (
    <DropdownMenu open={open} onOpenChange={setOpen} modal={false} {...props}>
      <DropdownMenuTrigger asChild>
        <ToolbarButton
          // A fixed width: the bar does not jump (or wrap) when the cursor moves to another block.
          className="w-[108px] text-foreground"
          pressed={open}
          tooltip={t('turnInto')}
          data-testid="rich-text-style"
          isDropdown
        >
          <span className="truncate">{selectedItem.label}</span>
        </ToolbarButton>
      </DropdownMenuTrigger>

      <DropdownMenuContent
        className="ignore-click-outside/toolbar min-w-0"
        onCloseAutoFocus={(e) => {
          e.preventDefault();
          editor.tf.focus();
        }}
        align="start"
      >
        <ToolbarMenuGroup
          value={value}
          onValueChange={(type) => {
            setBlockType(editor, type);
          }}
          label={t('turnInto')}
        >
          {turnIntoItems.map(({ icon, label, value: itemValue }) => (
            <DropdownMenuRadioItem
              key={itemValue}
              className="min-w-[180px] pl-2 *:first:[span]:hidden"
              value={itemValue}
            >
              <span className="pointer-events-none absolute right-2 flex size-3.5 items-center justify-center">
                <DropdownMenuItemIndicator>
                  <CheckIcon />
                </DropdownMenuItemIndicator>
              </span>
              {icon}
              {label}
            </DropdownMenuRadioItem>
          ))}
        </ToolbarMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
