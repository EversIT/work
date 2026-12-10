'use client';

import * as React from 'react';

import type { TComboboxInputElement, TMentionElement } from 'platejs';
import type { PlateElementProps } from 'platejs/react';

import { IS_APPLE, KEYS } from 'platejs';
import {
  PlateElement,
  useFocused,
  useReadOnly,
  useSelected,
} from 'platejs/react';
import { useTranslations } from 'next-intl';

import { cn } from '@/components/editor/plate/lib/utils';
import { useMounted } from '@/components/editor/plate/hooks/use-mounted';
import { usePeopleOffered } from '@/components/editor/people-context';
import { initials, matchPeople } from '@/lib/people';

import {
  InlineCombobox,
  InlineComboboxContent,
  InlineComboboxEmpty,
  InlineComboboxGroup,
  InlineComboboxGroupLabel,
  InlineComboboxInput,
  InlineComboboxItem,
} from './inline-combobox';

/** Somebody tagged with `@`: a pill with the name as it was when they were tagged. */
export function MentionElement(
  props: PlateElementProps<TMentionElement> & {
    prefix?: string;
  }
) {
  const { element } = props;
  const selected = useSelected();
  const focused = useFocused();
  const mounted = useMounted();
  const readOnly = useReadOnly();

  return (
    <PlateElement
      {...props}
      className={cn(
        'rich-mention inline-block align-baseline',
        !readOnly && 'cursor-pointer',
        selected && focused && 'ring-2 ring-pl-ring',
        element.children[0][KEYS.bold] === true && 'font-bold',
        element.children[0][KEYS.italic] === true && 'italic',
        element.children[0][KEYS.underline] === true && 'underline'
      )}
      attributes={{
        ...props.attributes,
        contentEditable: false,
        'data-slate-value': element.value,
        'data-mention': String(element.userId ?? ''),
        draggable: true,
      }}
    >
      {mounted && IS_APPLE ? (
        // Mac OS IME https://github.com/ianstormtaylor/slate/issues/3490
        <>
          {props.children}
          {props.prefix ?? '@'}
          {element.value}
        </>
      ) : (
        // Others like Android https://github.com/ianstormtaylor/slate/pull/5360
        <>
          {props.prefix ?? '@'}
          {element.value}
          {props.children}
        </>
      )}
    </PlateElement>
  );
}

/** What is typed after `@`: offers the project's people; choosing one inserts the mention. */
export function MentionInputElement(
  props: PlateElementProps<TComboboxInputElement>
) {
  const { editor, element } = props;
  const t = useTranslations('editor');
  const people = usePeopleOffered();
  const [search, setSearch] = React.useState('');
  const matches = matchPeople(people(), search);

  return (
    <PlateElement {...props} as="span">
      <InlineCombobox
        value={search}
        element={element}
        setValue={setSearch}
        showTrigger={false}
        trigger="@"
        filter={false}
      >
        <span className="inline-block rounded-md bg-pl-muted px-1.5 py-0.5 align-baseline text-sm ring-pl-ring focus-within:ring-2">
          @<InlineComboboxInput />
        </span>

        <InlineComboboxContent className="my-1.5" data-testid="mention-list">
          <InlineComboboxEmpty>{t('noPeople')}</InlineComboboxEmpty>

          <InlineComboboxGroup>
            <InlineComboboxGroupLabel>{t('people')}</InlineComboboxGroupLabel>
            {matches.map((person) => (
              <InlineComboboxItem
                key={person.id}
                value={person.id}
                data-testid="mention-option"
                onClick={() => {
                  editor.tf.insertNodes({
                    type: KEYS.mention,
                    userId: person.id,
                    value: person.label.slice(0, 200),
                    children: [{ text: '' }],
                  });
                  editor.tf.move({ unit: 'offset' });
                  editor.tf.insertText(' ');
                }}
              >
                {/* The initials are drawn by CSS, so the option's text is only the name. */}
                <span
                  aria-hidden
                  data-initials={initials(person.label)}
                  className="mr-2 flex size-5 shrink-0 items-center justify-center rounded-full bg-accent-soft text-[0.6rem] font-semibold text-accent-soft-foreground before:content-[attr(data-initials)]"
                />
                {person.label}
              </InlineComboboxItem>
            ))}
          </InlineComboboxGroup>
        </InlineComboboxContent>
      </InlineCombobox>

      {props.children}
    </PlateElement>
  );
}
