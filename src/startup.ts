// The repository kapygit opens on when it is started inside a Git folder.
import {fileURLToPath} from 'node:url';
import {repository, samePath} from './git.ts';

/** The checkout kapygit itself runs from (npm start, double-clicking run.bat): never a start repo. */
export const appCheckout = fileURLToPath(new URL('..', import.meta.url));

/**
 * The Git work tree containing `directory`, as the workspace already lists it when it does;
 * undefined outside a work tree or inside `appRoot`.
 */
export async function startRepository(directory: string, known: readonly string[], appRoot = appCheckout): Promise<string | undefined> {
  let root: string;
  try { root = await repository(directory); } catch { return undefined; }
  if (await samePath(root, appRoot)) return undefined;
  for (const item of known) if (await samePath(item, root)) return item;
  return root;
}
