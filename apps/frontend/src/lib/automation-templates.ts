import type { ModelDraft } from './automation-text';

/**
 * Ready-made rules, like Jira's template library. They are written with names (a status, a field)
 * exactly as the model's drafts are, so the same step that turns a draft into a rule fills in the
 * ids of the project the template is used in.
 */
export const TEMPLATES: { id: string; draft: ModelDraft }[] = [
  {
    id: 'welcome',
    draft: {
      name: 'Welcome new issues',
      trigger_type: 'card_created',
      trigger_config: {},
      steps: [
        {
          action_type: 'create_comment',
          config: {
            content: 'Thanks for reporting! We will triage this soon.',
          },
        },
      ],
    },
  },
  {
    id: 'done',
    draft: {
      name: 'Say thanks when done',
      trigger_type: 'stage_changed',
      trigger_config: { to: 'Done' },
      steps: [
        {
          action_type: 'create_comment',
          config: { content: '{{issue.key}} is done. Thanks, {{actor.name}}!' },
        },
      ],
    },
  },
  {
    id: 'priority',
    draft: {
      name: 'Triage by priority',
      trigger_type: 'card_created',
      trigger_config: {},
      steps: [
        {
          action_type: 'condition',
          config: { field: 'Priority', operator: 'equals', value: 'High' },
        },
        {
          action_type: 'create_comment',
          config: { content: 'High priority: please look at this today.' },
        },
        { action_type: 'else_branch', config: {} },
        {
          action_type: 'create_comment',
          config: { content: 'Added to the backlog. We will get to it.' },
        },
      ],
    },
  },
  {
    id: 'due',
    draft: {
      name: 'Remind a day before the due date',
      trigger_type: 'date_arrives',
      trigger_config: { field: 'due_at', offset_minutes: -1440 },
      steps: [
        {
          action_type: 'create_comment',
          config: { content: '{{issue.key}} is due tomorrow.' },
        },
      ],
    },
  },
  {
    id: 'weekly',
    draft: {
      name: 'Weekly nudge for work in progress',
      trigger_type: 'scheduled',
      trigger_config: {
        every: 'week',
        weekday: 0,
        at: '09:00',
        stage: 'In progress',
      },
      steps: [
        {
          action_type: 'create_comment',
          config: {
            content: 'Is this still in progress? Please add a short update.',
          },
        },
      ],
    },
  },
  {
    id: 'clone',
    draft: {
      name: 'Clone an issue by hand',
      trigger_type: 'manual',
      trigger_config: {},
      steps: [
        { action_type: 'clone_card', config: {} },
        {
          action_type: 'log_action',
          config: { message: 'Cloned {{issue.key}}' },
        },
      ],
    },
  },
];
