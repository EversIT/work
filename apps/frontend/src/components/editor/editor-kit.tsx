'use client';

import {
  BlockquoteRules,
  BoldRules,
  CodeRules,
  HeadingRules,
  HighlightRules,
  HorizontalRuleRules,
  ItalicRules,
  MarkComboRules,
  StrikethroughRules,
  UnderlineRules,
} from '@platejs/basic-nodes';
import {
  BlockquotePlugin,
  BoldPlugin,
  CodePlugin,
  H1Plugin,
  H2Plugin,
  H3Plugin,
  H4Plugin,
  H5Plugin,
  H6Plugin,
  HighlightPlugin,
  HorizontalRulePlugin,
  ItalicPlugin,
  KbdPlugin,
  StrikethroughPlugin,
  SubscriptPlugin,
  SuperscriptPlugin,
  UnderlinePlugin,
} from '@platejs/basic-nodes/react';
import {
  FontBackgroundColorPlugin,
  FontColorPlugin,
  TextAlignPlugin,
} from '@platejs/basic-styles/react';
import { CalloutPlugin } from '@platejs/callout/react';
import { ColumnItemPlugin, ColumnPlugin } from '@platejs/layout/react';
import { CodeBlockRules } from '@platejs/code-block';
import {
  CodeBlockPlugin,
  CodeLinePlugin,
  CodeSyntaxPlugin,
} from '@platejs/code-block/react';
import { DatePlugin } from '@platejs/date/react';
import { DndPlugin } from '@platejs/dnd';
import { IndentPlugin } from '@platejs/indent/react';
import { LinkRules } from '@platejs/link';
import { LinkPlugin } from '@platejs/link/react';
import {
  BulletedListRules,
  isOrderedList,
  OrderedListRules,
  TaskListRules,
} from '@platejs/list';
import { ListPlugin } from '@platejs/list/react';
import { MarkdownPlugin } from '@platejs/markdown';
import { MentionInputPlugin, MentionPlugin } from '@platejs/mention/react';
import {
  BlockSelectionPlugin,
  CursorOverlayPlugin,
} from '@platejs/selection/react';
import { SlashInputPlugin, SlashPlugin } from '@platejs/slash-command/react';
import {
  TableCellHeaderPlugin,
  TableCellPlugin,
  TablePlugin,
  TableRowPlugin,
} from '@platejs/table/react';
import { TogglePlugin } from '@platejs/toggle/react';
import { common, createLowlight } from 'lowlight';
import {
  type AnyPluginConfig,
  type SlateEditor,
  createSlatePlugin,
  ElementApi,
  ExitBreakPlugin,
  KEYS,
  TrailingBlockPlugin,
} from 'platejs';
import { safeHref } from '../../lib/rich';
import {
  BlockPlaceholderPlugin,
  createPlatePlugin,
  ParagraphPlugin,
} from 'platejs/react';
import { DndProvider } from 'react-dnd';
import { HTML5Backend } from 'react-dnd-html5-backend';
import remarkGfm from 'remark-gfm';

import { BlockDraggable } from './plate/ui/block-draggable';
import { BlockList } from './plate/ui/block-list';
import { BlockSelection } from './plate/ui/block-selection';
import { BlockquoteElement } from './plate/ui/blockquote-node';
import { CalloutElement } from './plate/ui/callout-node';
import {
  CodeBlockElement,
  CodeLineElement,
  CodeSyntaxLeaf,
} from './plate/ui/code-block-node';
import { CodeLeaf } from './plate/ui/code-node';
import { CursorOverlay } from './plate/ui/cursor-overlay';
import {
  FileElement,
  ImageElement,
  LegacyMacroElement,
  PropertiesReportElement,
  IssueEmbedElement,
  ChildPagesElement,
  ColumnElement,
  ColumnGroupElement,
  StatusElement,
  TocElement,
} from './plate/ui/custom-nodes';
import { DateElement } from './plate/ui/date-node';
import { FloatingToolbar } from './plate/ui/floating-toolbar';
import {
  H1Element,
  H2Element,
  H3Element,
  H4Element,
  H5Element,
  H6Element,
} from './plate/ui/heading-node';
import { HighlightLeaf } from './plate/ui/highlight-node';
import { HrElement } from './plate/ui/hr-node';
import { KbdLeaf } from './plate/ui/kbd-node';
import { LinkElement } from './plate/ui/link-node';
import { LinkFloatingToolbar } from './plate/ui/link-toolbar';
import { MentionElement, MentionInputElement } from './plate/ui/mention-node';
import { ParagraphElement } from './plate/ui/paragraph-node';
import { SlashInputElement } from './plate/ui/slash-node';
import {
  TableCellElement,
  TableCellHeaderElement,
  TableElement,
  TableRowElement,
} from './plate/ui/table-node';
import { ToggleElement } from './plate/ui/toggle-node';
import { FloatingToolbarButtons } from './toolbar-buttons';

const lowlight = createLowlight(common);

const notInCode = (editor: SlateEditor) =>
  !editor.api.some({ match: { type: editor.getType(KEYS.codeBlock) } });

const heading = (
  plugin: typeof H1Plugin,
  component: typeof H1Element,
  level: number,
) =>
  plugin.configure({
    inputRules: [HeadingRules.markdown()],
    node: { component },
    rules: { break: { empty: 'reset' } },
    shortcuts: { toggle: { keys: `mod+alt+${level}` } },
  });

/** Blocks indented as list items and by Tab: everything with text, plus images. */
const INDENTED = [
  ...KEYS.heading,
  KEYS.p,
  KEYS.blockquote,
  KEYS.codeBlock,
  KEYS.toggle,
  KEYS.img,
];

/** Elements of our own: uploaded images, imported status lozenges and imported macros. */
const CustomNodes = [
  createPlatePlugin({
    key: KEYS.img,
    node: { isElement: true, isVoid: true, component: ImageElement },
  }),
  createPlatePlugin({
    key: 'file',
    node: { isElement: true, isVoid: true, component: FileElement },
  }),
  createPlatePlugin({
    key: 'status',
    node: {
      isElement: true,
      isInline: true,
      isVoid: true,
      component: StatusElement,
    },
  }),
  createPlatePlugin({
    key: 'legacy_macro',
    node: { isElement: true, isVoid: true, component: LegacyMacroElement },
  }),
  createPlatePlugin({
    key: 'child_pages',
    node: { isElement: true, isVoid: true, component: ChildPagesElement },
  }),
  createPlatePlugin({
    key: 'toc',
    node: { isElement: true, isVoid: true, component: TocElement },
  }),
  createPlatePlugin({
    key: 'issue_embed',
    node: { isElement: true, isVoid: true, component: IssueEmbedElement },
  }),
  createPlatePlugin({
    key: 'properties_report',
    node: { isElement: true, isVoid: true, component: PropertiesReportElement },
  }),
];

/**
 * The editor's plugins, the same for every editor here (comments, fields, descriptions, wiki):
 * only what the server stores (see `domain/rich.rs`). Typing Markdown (`# `, `- `, `**x**`,
 * `> `, ```` ``` ````) formats as you go; pasted Markdown becomes formatted text.
 *
 * `document` adds what only makes sense in long texts: drag handles and block selection.
 */
export function editorPlugins({
  document,
  placeholder,
}: {
  document: boolean;
  placeholder: string;
}): AnyPluginConfig[] {
  return [
    ParagraphPlugin.withComponent(ParagraphElement),
    heading(H1Plugin, H1Element, 1),
    heading(H2Plugin, H2Element, 2),
    heading(H3Plugin, H3Element, 3),
    heading(H4Plugin, H4Element, 4),
    heading(H5Plugin, H5Element, 5),
    heading(H6Plugin, H6Element, 6),
    BlockquotePlugin.configure({
      inputRules: [BlockquoteRules.markdown()],
      node: { component: BlockquoteElement },
      shortcuts: { toggle: { keys: 'mod+shift+period' } },
    }),
    HorizontalRulePlugin.configure({
      inputRules: [
        HorizontalRuleRules.markdown({ variant: '-' }),
        HorizontalRuleRules.markdown({ variant: '_' }),
      ],
      node: { component: HrElement },
    }),

    BoldPlugin.configure({
      inputRules: [
        BoldRules.markdown({ variant: '*' }),
        BoldRules.markdown({ variant: '_' }),
        MarkComboRules.markdown({ variant: 'boldItalic' }),
      ],
    }),
    ItalicPlugin.configure({
      inputRules: [
        ItalicRules.markdown({ variant: '*' }),
        ItalicRules.markdown({ variant: '_' }),
      ],
    }),
    UnderlinePlugin.configure({ inputRules: [UnderlineRules.markdown()] }),
    StrikethroughPlugin.configure({
      inputRules: [StrikethroughRules.markdown()],
      shortcuts: { toggle: { keys: 'mod+shift+x' } },
    }),
    CodePlugin.configure({
      inputRules: [CodeRules.markdown()],
      node: { component: CodeLeaf },
      shortcuts: { toggle: { keys: 'mod+e' } },
    }),
    SubscriptPlugin,
    SuperscriptPlugin,
    HighlightPlugin.configure({
      inputRules: [HighlightRules.markdown({ variant: '==' })],
      node: { component: HighlightLeaf },
      shortcuts: { toggle: { keys: 'mod+shift+h' } },
    }),
    KbdPlugin.withComponent(KbdLeaf),
    FontColorPlugin,
    FontBackgroundColorPlugin,
    TextAlignPlugin.configure({
      inject: {
        nodeProps: {
          defaultNodeValue: 'start',
          nodeKey: 'align',
          styleKey: 'textAlign',
          validNodeValues: [
            'start',
            'left',
            'center',
            'right',
            'end',
            'justify',
          ],
        },
        targetPlugins: [...KEYS.heading, KEYS.p, KEYS.img],
      },
    }),

    IndentPlugin.configure({
      inject: { targetPlugins: INDENTED },
      options: { offset: 24 },
    }),
    ListPlugin.configure({
      inputRules: [
        BulletedListRules.markdown({ variant: '-' }),
        BulletedListRules.markdown({ variant: '*' }),
        OrderedListRules.markdown({ variant: '.' }),
        OrderedListRules.markdown({ variant: ')' }),
        TaskListRules.markdown({ checked: false }),
        TaskListRules.markdown({ checked: true }),
      ],
      inject: {
        nodeProps: {
          nodeKey: KEYS.listType,
          query: ({ nodeProps }) => {
            const element = nodeProps.element;
            return !!element?.listStyleType && !isOrderedList(element);
          },
          transformProps: ({ props }) => ({
            ...props,
            role: 'listitem',
            style: { ...props.style, display: 'list-item' },
          }),
        },
        targetPlugins: INDENTED,
      },
      render: { belowNodes: BlockList },
    }),
    TogglePlugin.withComponent(ToggleElement),
    ColumnPlugin.withComponent(ColumnGroupElement),
    ColumnItemPlugin.withComponent(ColumnElement),

    // A link whose address the server would refuse (`javascript:` …) is plain text here too, however
    // it came in: typed, pasted as Markdown or HTML, or from another person.
    createSlatePlugin({ key: 'safe-links' }).overrideEditor(
      ({ editor, tf: { normalizeNode } }) => ({
        transforms: {
          normalizeNode(entry, options) {
            const [node, path] = entry;
            if (
              ElementApi.isElement(node) &&
              node.type === KEYS.link &&
              !safeHref(node.url)
            ) {
              editor.tf.unwrapNodes({ at: path });
              return;
            }
            normalizeNode(entry, options);
          },
        },
      }),
    ),
    LinkPlugin.configure({
      inputRules: [
        LinkRules.markdown(),
        LinkRules.autolink({ variant: 'paste' }),
        LinkRules.autolink({ variant: 'space' }),
        LinkRules.autolink({ variant: 'break' }),
      ],
      // What the server accepts (`safe_href`): no javascript:, data: or tel:.
      options: { allowedSchemes: ['http', 'https', 'mailto'] },
      render: {
        node: LinkElement,
        afterEditable: () => <LinkFloatingToolbar />,
      },
    }),

    TablePlugin.withComponent(TableElement),
    TableRowPlugin.withComponent(TableRowElement),
    TableCellPlugin.withComponent(TableCellElement),
    TableCellHeaderPlugin.withComponent(TableCellHeaderElement),

    CodeBlockPlugin.configure({
      inputRules: [CodeBlockRules.markdown({ on: 'match' })],
      node: { component: CodeBlockElement },
      options: { lowlight },
      shortcuts: { toggle: { keys: 'mod+alt+8' } },
    }),
    CodeLinePlugin.withComponent(CodeLineElement),
    CodeSyntaxPlugin.withComponent(CodeSyntaxLeaf),

    CalloutPlugin.withComponent(CalloutElement),
    DatePlugin.withComponent(DateElement),
    ...CustomNodes,

    MentionPlugin.configure({
      options: { triggerPreviousCharPattern: /^$|^[\s"'(]$/ },
    }).withComponent(MentionElement),
    MentionInputPlugin.withComponent(MentionInputElement),
    SlashPlugin.configure({
      options: { triggerQuery: notInCode },
    }),
    SlashInputPlugin.withComponent(SlashInputElement),

    MarkdownPlugin.configure({ options: { remarkPlugins: [remarkGfm] } }),
    ExitBreakPlugin.configure({
      shortcuts: {
        insert: { keys: 'mod+enter' },
        insertBefore: { keys: 'mod+shift+enter' },
      },
    }),
    // Pages hint in the empty line the cursor is on; small editors show one hint for the whole
    // field, also before it is clicked (see `EditorFrame`).
    BlockPlaceholderPlugin.configure({
      options: {
        className:
          'before:absolute before:cursor-text before:text-muted-foreground/80 before:content-[attr(placeholder)]',
        placeholders: { [KEYS.p]: placeholder },
        query: ({ editor, path }) =>
          path.length === 1 && (document || editor.children.length > 1),
      },
    }),

    ...(document
      ? [
          // A long text always ends in an empty line to type into, after a table or code too.
          TrailingBlockPlugin,
          BlockSelectionPlugin.configure({
            options: {
              isSelectable: (element) =>
                !(
                  [KEYS.codeLine, KEYS.td, KEYS.th, KEYS.tr] as string[]
                ).includes(element.type),
            },
            render: { belowRootNodes: BlockSelection as never },
          }),
          DndPlugin.configure({
            options: { enableScroller: true },
            render: {
              aboveNodes: BlockDraggable,
              aboveSlate: ({ children }) => (
                <DndProvider backend={HTML5Backend}>{children}</DndProvider>
              ),
            },
          }),
        ]
      : []),
    CursorOverlayPlugin.configure({
      render: { afterEditable: () => <CursorOverlay /> },
    }),
    // Over selected text: emphasis, highlight, link. Inside the editor, where Slate's context is.
    createPlatePlugin({
      key: 'floating-toolbar',
      render: {
        afterEditable: () => (
          <FloatingToolbar>
            <FloatingToolbarButtons />
          </FloatingToolbar>
        ),
      },
    }),
  ];
}
