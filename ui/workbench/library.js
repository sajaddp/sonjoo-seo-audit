import { mount, unmount } from 'svelte';
import Portfolio from '../studio/src/library/Portfolio.svelte';
import Site from '../studio/src/library/Site.svelte';
import Schedules from '../studio/src/library/Schedules.svelte';
import History from '../studio/src/library/History.svelte';
import { isolateLtr, t } from './locale.js';
import { safeAddress } from './core.js';
import ProfilePage from '../studio/src/library/ProfilePage.svelte';
import SiteMenu from '../studio/src/library/SiteMenu.svelte';

export const PAGE_SIZE = 25;

export function pathFor(path, filters = {}) {
  const search = new URLSearchParams(Object.entries(filters).filter(([, value]) => value));
  return search.size ? `${path}?${search}` : path;
}

export function websiteOrigin(value) {
  const url = safeAddress(value);
  return url ? new URL(url).origin : undefined;
}

export function magnitude(value) {
  return Number.isFinite(value) ? `${value > 0 ? '+' : value < 0 ? '−' : ''}${Math.abs(value)}` : '—';
}

export function cadence(schedule) {
  if (!schedule) return { label: t('Unscheduled'), tone: 'neutral' };
  if (!schedule.enabled) return { label: t('Paused'), tone: 'warning' };
  return { label: schedule.monitorMinutes ? schedule.monitorMinutes + ' min' : schedule.intervalHours === 24 ? t('Daily') : t('Weekly'), tone: 'positive' };
}

export function pointChange(value) {
  return t(Math.abs(value) === 1 ? '{value} point' : '{value} points', { value: isolateLtr(magnitude(value)) });
}

export function binding(value) {
  return value === 'default' || value === 'frozen'
    ? { profileMode: value } : { profileMode: 'named', profileId: Number(value) };
}

let menu;

export function siteMenu(domain, active, origin) {
  const link = document.getElementById('project-link');
  link.href = pathFor('/sites', {domain});
  link.textContent = domain;
  if (menu) unmount(menu);
  menu = mount(SiteMenu, { target: document.getElementById('section-nav'), props: { domain, active, origin } });
}

export function renderSites(main, { url }) {
  if (url.hash === '#crawl-profiles' || url.searchParams.has('profileSite')) {
    return mount(ProfilePage, { target: main, props: { initialUrl: url.searchParams.get('profileSite') || '' } });
  }
  const domain = url.searchParams.get('domain');
  if (domain) {
    main.classList.add('studio-overview');
    return mount(Site, { target: main, props: { domain } });
  }
  main.classList.add('studio-library');
  mount(Portfolio, { target: main });
}

export function renderLibrary(main) {
  main.classList.add('studio-library');
  mount(History, { target: main });
}

export function renderSchedules(main) {
  main.classList.add('studio-library');
  mount(Schedules, { target: main });
}
