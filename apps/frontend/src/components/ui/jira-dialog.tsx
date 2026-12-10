'use client';

import { SidePanel, type PanelSize } from './side-panel';

export { PanelCloseButton } from './side-panel';

/**
 * The app's window for a form or a detail: a panel at the right edge (see `SidePanel`), not a
 * dialog that blocks the page. The name stays from when it was Jira's modal.
 */
export function JiraDialog(props: {
  isOpen: boolean;
  onClose: () => void;
  title: string;
  /** Replaces the default title bar (used by the issue view). */
  header?: React.ReactNode;
  children: React.ReactNode;
  footer?: React.ReactNode;
  size?: PanelSize;
  testId?: string;
  focusField?: boolean;
}) {
  return <SidePanel {...props} />;
}
