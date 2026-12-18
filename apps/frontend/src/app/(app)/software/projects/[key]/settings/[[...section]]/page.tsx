import { notFound } from 'next/navigation';
import {
  AutomationRoute,
  WorkspaceSettingsRoute,
} from '../../../../../../../components/shell/route-pages';
import { staticParams } from '../../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.workspaceSettings;

export default async function Page({
  params,
  searchParams,
}: {
  params: Promise<{ key: string; section?: string[] }>;
  searchParams: Promise<{
    list?: string;
    describe?: string;
    template?: string;
  }>;
}) {
  const { section = [] } = await params;
  // An automation rule: `settings/automations/rule/<id>`.
  if (
    section[0] === 'automations' &&
    section[1] === 'rule' &&
    section[2] &&
    section.length === 3
  ) {
    const { list, describe, template } = await searchParams;
    return (
      <AutomationRoute
        id={section[2]}
        listId={list}
        describe={describe}
        template={template}
      />
    );
  }
  if (section.length > 1) notFound();
  return <WorkspaceSettingsRoute segment={section[0]} />;
}
