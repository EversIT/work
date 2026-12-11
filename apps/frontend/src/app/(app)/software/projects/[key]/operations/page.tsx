import { redirect } from 'next/navigation';
import { staticParams } from '../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.workspace;

/** Operations open on the alerts. */
export default async function Page({
  params,
}: {
  params: Promise<{ key: string }>;
}) {
  const { key } = await params;
  redirect(`/software/projects/${key}/operations/alerts`);
}
