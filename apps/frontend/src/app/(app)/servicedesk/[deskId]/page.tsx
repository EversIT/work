import { PortalDeskPage } from '../../../../components/portal/portal';
import { staticParams } from '../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.serviceDesk;

export default async function Page({
  params,
}: {
  params: Promise<{ deskId: string }>;
}) {
  const { deskId } = await params;
  return <PortalDeskPage deskId={deskId} />;
}
