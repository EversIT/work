// Smaller parts of the demo API: Slack, secrets of automations, settings of installed apps, and
// the everyday edits that would otherwise seem to do nothing.
import type { CardTypeRow, ViewOut } from '../api/generated/model';
import { done, notFound, ok, type On } from './http';

type Deps = {
  views: () => ViewOut[];
  removeView: (id: string) => void;
  cardTypes: () => CardTypeRow[];
};

export function moreRoutes(on: On, db: Deps) {
  on('GET', '/integrations/slack/channels', () =>
    ok([
      { id: 'C1', name: 'releases' },
      { id: 'C2', name: 'on-call' },
    ]),
  );
  // Connecting needs Slack itself: the button leads back to where it was.
  on('GET', '/integrations/slack/auth-url', () => ok({ url: '#' }));
  on('GET', '/automations/{id}/signing-secret', () =>
    ok({ secret: 'whsec_demo_only_not_a_secret' }),
  );
  on('GET', '/admin/extensions/apps/{id}/service', () =>
    ok({ granted: false, projects: [] }),
  );
  on('GET', '/admin/extensions/apps/{id}/settings', () =>
    ok({
      allow_private: false,
      can_connect: false,
      connected: false,
      credentials: [],
      fields: [],
    }),
  );
  on('DELETE', '/views/{id}', ({ p }) => {
    if (!db.views().some((v) => v.id === p[0])) return notFound();
    db.removeView(p[0]);
    return done();
  });
  on('PATCH', '/card-types/{id}', ({ p, b }) => {
    const t = db.cardTypes().find((x) => x.id === p[0]);
    if (!t) return notFound();
    Object.assign(t, b);
    return ok(t);
  });
}
