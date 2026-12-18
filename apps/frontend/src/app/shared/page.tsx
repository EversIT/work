import { Suspense } from 'react';
import { SharedPage } from '../../components/wiki/shared-page';

export default function Page() {
  return (
    <Suspense>
      <SharedPage />
    </Suspense>
  );
}
