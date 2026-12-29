import { api } from './core.js';

const endpoint = '/api/profiles';

export function normalizeWebsiteAddress(value) {
  value = value.trim();
  if (!value || /^[/?#]|[\t\r\n\\]/u.test(value)) return '';
  const explicit = /^[a-z][a-z\d+.-]*:\/\//i.test(value);
  const authority = value.split(/[/?#]/, 1)[0];
  if (!explicit && !authority.includes('.') && !authority.startsWith('[') && !/^localhost(?::\d+)?$/i.test(authority)) return '';
  try {
    const url = new URL(explicit ? value : `https://${value}`);
    return ['http:', 'https:'].includes(url.protocol) && url.hostname && !url.username && !url.password ? url.href : '';
  } catch {
    return '';
  }
}

export function profileHref(url) {
  return '/sites?' + new URLSearchParams({ profileSite: url }) + '#crawl-profiles';
}

export async function loadCrawlProfiles(url) {
  const response = await api(endpoint + '?' + new URLSearchParams({ url }));
  return Array.isArray(response) ? response : response.profiles;
}

export const profileLabel = (profile) => profile.isDefault ? `${profile.name} (site default)` : profile.name;
export const profileScope = (options = {}) => options.urlList ? 'list' : options.crawl === true ? 'crawl' : 'single';
export const profileRendering = (options = {}, fallback = false) => options.measureCwv ?? Boolean(options.mobile || options.simulateInteraction || fallback);
