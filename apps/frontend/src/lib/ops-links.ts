import {
  getOpsAlert,
  getOpsIncident,
} from '../api/generated/operations/operations';
import { getWorkspace } from '../api/generated/workspaces/workspaces';
import { body } from './api';
import { BASE_PATH, routes } from './routes';

/**
 * Where a notification about an alert or incident leads. It names the alert or incident by id
 * only; the address uses the workspace key and the number, so both are looked up.
 */
export async function opsHref(
  type: string | null | undefined,
  id: string | null | undefined,
): Promise<string | null> {
  if (!id || (type !== 'ops_alert' && type !== 'ops_incident')) return null;
  try {
    const item =
      type === 'ops_alert'
        ? body(await getOpsAlert(id))
        : body(await getOpsIncident(id));
    if (!item) return null;
    const ws = body(await getWorkspace(item.workspace_id));
    if (!ws) return null;
    return type === 'ops_alert'
      ? routes.opsAlert(ws.key_prefix, item.number)
      : routes.opsIncident(ws.key_prefix, item.number);
  } catch {
    return null;
  }
}

/** An absolute link the server built (`https://work.example/…`) as an address inside the app. */
export function appPath(url: string): string | null {
  try {
    const path = new URL(url).pathname;
    const inside =
      BASE_PATH && path.startsWith(BASE_PATH)
        ? path.slice(BASE_PATH.length)
        : path;
    return inside.startsWith('/') ? inside : null;
  } catch {
    return null;
  }
}
