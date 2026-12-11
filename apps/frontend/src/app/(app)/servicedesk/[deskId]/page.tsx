import { PortalDeskPage } from '../../../../components/portal/portal';

export default async function Page({
  params,
}: {
  params: Promise<{ deskId: string }>;
}) {
  const { deskId } = await params;
  return <PortalDeskPage deskId={deskId} />;
}
