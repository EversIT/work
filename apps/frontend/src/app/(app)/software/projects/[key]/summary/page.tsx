import { WorkspaceHomeRoute } from '../../../../../../components/shell/route-pages';
import { staticParams } from '../../../../../../demo/static-params';

/** The addresses the static demo is built with (only there; the app renders on request). */
export const generateStaticParams = staticParams.workspace;

export default function Page() {
  return <WorkspaceHomeRoute />;
}
