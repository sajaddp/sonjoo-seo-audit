import catalog from './locales.json' with { type: 'json' };

export const languages = catalog.languages;
let saved;
try {
  saved = globalThis.localStorage?.getItem('sonjoo-language');
} catch { /* Use the default language when browser storage is disabled. */ }

export const language = saved && Object.hasOwn(languages, saved) ? saved : catalog.default;
export const translated = language !== catalog.default;
const root = globalThis.document?.documentElement;
if (root) {
  root.lang = language;
  root.dir = languages[language].dir;
}

// Keep URLs and numeric ranges in reading order inside translated RTL sentences.
export function isolateLtr(value) {
  return root?.dir === 'rtl' ? `\u2066${value}\u2069` : value;
}

// English interface copy doubles as the key. Substitute values only after translation.
export function t(value, params) {
  if (typeof value !== 'string' || (!translated && !params)) return value;
  const key = value.trim();
  const text = translated ? catalog.messages[key]?.[language] : null;
  const result = text ? value.replace(key, () => text) : value;
  return params ? result.replace(/\{(\w+)\}/g, (token, name) => params[name] ?? token) : result;
}
