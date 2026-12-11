import { WorkspaceHomeRoute } from '../../../../../../components/shell/route-pages';
import { staticParams } from '../../../../../../demo/static-params';

/** The addresses the static demo is built with (none otherwise). */
export const generateStaticParams = staticParams.workspace;

export default function Page() {
  return <WorkspaceHomeRoute />;
}
