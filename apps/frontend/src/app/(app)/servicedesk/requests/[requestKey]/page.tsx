import { PortalRequestPage } from '../../../../../components/portal/portal';
import { staticParams } from '../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.serviceRequest;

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
