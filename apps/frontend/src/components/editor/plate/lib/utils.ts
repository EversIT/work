import { clsx, type ClassValue } from 'clsx';
import { useCallback, type Ref } from 'react';
import { twMerge } from 'tailwind-merge';

/** Joins class names; later Tailwind classes win over earlier ones (shadcn's `cn`). */
export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/** Calls `fn` once calls have stopped for `wait` ms (what the Plate UI files took from lodash). */
export function debounce<A extends unknown[]>(
  fn: (...args: A) => void,
  wait: number,
) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const run = (...args: A) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), wait);
  };
  return Object.assign(run, { cancel: () => clearTimeout(timer) });
}

/** Sets a ref of either kind (callback or object). */
function setRef<T>(ref: Ref<T> | undefined, node: T | null) {
  if (typeof ref === 'function') ref(node);
  else if (ref) Object.assign(ref, { current: node });
}

/** One ref callback that sets all given refs (what `@udecode/cn` offered the Plate UI files). */
export function useComposedRef<T>(a?: Ref<T>, b?: Ref<T>, c?: Ref<T>) {
  return useCallback(
    (node: T | null) => {
      setRef(a, node);
      setRef(b, node);
      setRef(c, node);
    },
    [a, b, c],
  );
}
