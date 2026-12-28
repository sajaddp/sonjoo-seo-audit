import { language, t } from './locale.js';
import { safeAddress } from './core.js';

const counts = new Intl.NumberFormat(language);
export const decimals = new Intl.NumberFormat(language, { maximumFractionDigits: 3 });
export const count = value => Number.isFinite(value) ? counts.format(value) : null;
export const time = value => Number.isFinite(value) ? decimals.format(value) + ' ms' : null;
export const measurement = value => value === '' ? t('Missing') : value;

export function observation(section) {
  if (Array.isArray(section)) return { state: 'measured', items: section, total: section.length };
  return section ?? { state: 'unavailable', items: [], total: 0 };
}

export function sectionMessage(section, empty) {
  if (section.state === 'unavailable') return t('This evidence is unavailable in this report.');
  if (section.state === 'unmeasured') return t('This evidence was not measured for this URL.');
  return empty;
}

export function affectedResources(details, url) {
  const urls = new Map();
  const fields = ['url', 'href', 'src', 'targetUrl', 'resourceUrl', 'imageUrl', 'scriptUrl', 'assetUrl'];
  const walk = (value, depth) => {
    if (urls.size >= 8 || !value || depth > 3 || typeof value !== 'object') return;
    if (Array.isArray(value)) {
      for (const item of value.slice(0, 12)) walk(item, depth + 1);
      return;
    }
    for (const field of fields) {
      const candidate = value[field];
      if (typeof candidate !== 'string' || !/^(?:https?:\/\/|\/)/i.test(candidate)) continue;
      try {
        const href = safeAddress(new URL(candidate, url).href);
        if (href && href !== url && urls.size < 8) urls.set(href, value.statusCode ?? value.status);
      } catch {
        // Keep malformed resource addresses in the recorded technical evidence.
      }
    }
    for (const part of Object.values(value).slice(0, 30)) walk(part, depth + 1);
  };
  walk(details, 0);
  return [...urls];
}
