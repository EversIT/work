'use client';

import * as React from 'react';

import type { TCalloutElement } from 'platejs';

import { PlateElement } from 'platejs/react';

import { cn } from '@/components/editor/plate/lib/utils';
import {
  calloutClass,
  calloutStyle,
  calloutVariant,
} from '@/components/editor/shared';

export { CALLOUT_VARIANTS, calloutStyle } from '@/components/editor/shared';

/** A callout (Confluence's panel): icon and colour follow its kind. */
export function CalloutElement({
  className,
  ...props
}: React.ComponentProps<typeof PlateElement>) {
  const variant = calloutVariant((props.element as TCalloutElement).variant);
  const { icon: Icon, className: tone } = calloutStyle[variant];
  return (
    <PlateElement
      {...props}
      className={cn(calloutClass, tone, className)}
      attributes={{ ...props.attributes, 'data-panel': variant } as never}
    >
      <Icon
        className="mt-[0.2em] size-4 shrink-0"
        contentEditable={false}
        aria-hidden
      />
      <div className="min-w-0 flex-1">{props.children}</div>
    </PlateElement>
  );
}
