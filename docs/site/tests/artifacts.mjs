import { statSync } from 'node:fs';
import { resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { base } from '../site.config.mjs';

export const dist = fileURLToPath(new URL('../dist', import.meta.url));
const root = dist + sep;

export function builtFile(pathname) {
  if (pathname !== base && !pathname.startsWith(base + '/')) return undefined;
  const suffix = decodeURIComponent(pathname.slice(base.length));
  let path = resolve(dist, '.' + (suffix || '/'));
  if (path !== dist && !path.startsWith(root)) return undefined;
  if (statSync(path, { throwIfNoEntry: false })?.isDirectory()) path = resolve(path, 'index.html');
  if (statSync(path, { throwIfNoEntry: false })?.isFile()) return path;
}
