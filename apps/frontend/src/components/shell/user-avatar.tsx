'use client';

import { Avatar } from '@heroui/react';
import { initials } from '../../lib/format';
import { useLogo } from '../../lib/logos';

/** A person's picture: their own, when they set one, else the initials. */
export function UserAvatar({
  user,
  size = 'sm',
}: {
  /** `id` (the person) or `user_id` (a member of something) says whose picture it is. */
  user: {
    id?: string;
    user_id?: string;
    first_name: string;
    last_name: string;
  };
  size?: 'sm' | 'md' | 'lg';
}) {
  const picture = useLogo(undefined, 'user', user.id ?? user.user_id);
  return (
    <Avatar size={size}>
      {picture && <Avatar.Image src={picture} alt="" />}
      <Avatar.Fallback>{initials(user)}</Avatar.Fallback>
    </Avatar>
  );
}
