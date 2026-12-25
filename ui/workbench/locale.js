// Look up only interface copy. Never translate arbitrary DOM text or captured data.
export const persian = globalThis.document?.documentElement?.lang === 'fa';
const messages = persian ? (await import('./fa.js')).default : null;

export function t(value) {
  if (!messages || typeof value !== 'string') return value;
  const key = value.trim();
  return Object.hasOwn(messages, key) ? value.replace(key, () => messages[key]) : value;
}
