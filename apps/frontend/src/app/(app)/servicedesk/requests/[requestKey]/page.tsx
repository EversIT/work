import { PortalRequestPage } from '../../../../../components/portal/portal';

// Not `[key]` or `[issueKey]`: the shell reads those as a workspace to open, and a customer is in
// none of the desk's workspaces.
export default async function Page({
  params,
}: {
  params: Promise<{ requestKey: string }>;
}) {
  const { requestKey } = await params;
  return <PortalRequestPage issueKey={requestKey.toUpperCase()} />;
}
