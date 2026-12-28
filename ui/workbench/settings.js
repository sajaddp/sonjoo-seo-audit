import { aiSettings } from './prompts.js';
import { mount } from 'svelte';
import Preferences from '../studio/src/Preferences.svelte';
import { t } from './locale.js';
import { clearFieldCache } from './tools.js';
import { searchConsoleSettings } from './search-console.js';
import { api, confirmDeletion, el, pageHeader } from './core.js';

function clearAuditData(local, session) {
  clearFieldCache();
  local.removeItem('sonjoo.bookmarks');
  document.dispatchEvent(new CustomEvent('sonjoo:projects', { detail: [] }));
  for (const key of Object.keys(local)) {
    if (key.startsWith('sonjoo.ga4.') || key.startsWith('sonjoo.rank.') ||
        key.startsWith('sonjoo.inventory.segments.')) local.removeItem(key);
  }
  for (const key of Object.keys(session)) {
    if (key.startsWith('sonjoo.lab.') || key === 'sonjoo-completed-report') session.removeItem(key);
  }
}

export function renderSettings(main) {
  const clear = el('button', { type: 'button', class: 'button danger' }, t('Clear local database'));
  const status = el('p', { role: 'status' });
  clear.onclick = () => {
    status.textContent = '';
    confirmDeletion(t('Delete local data?'),
      t('This removes saved audits, comparisons, checklists, target phrases, crawl schedules and the temporary report. It also clears Analytics snapshots, keyword rankings and segments in this browser and performance results in this tab. Log projects and downloaded files remain.'),
      t('Delete local data'), async () => {
        await api('/api/database/clear', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ confirm: true }),
        });
        try {
          clearAuditData(localStorage, sessionStorage);
          status.textContent = t('Local database cleared.');
        } catch {
          status.textContent = t('Database cleared. Clear site data in your browser to remove cached observations.');
        }
      });
  };

  const settings = el('div', { class: 'workspace-settings' });
  mount(Preferences, { target: settings });
  main.append(pageHeader({ title: t('Settings') }), settings);
  settings.append(
    aiSettings(),
    searchConsoleSettings(),
    el('section', { 'aria-labelledby': 'sheets-title' },
      el('div', {}, el('h2', { id: 'sheets-title' }, 'Google Sheets'),
        el('p', {}, t('Export audits or filtered log results to your Google Drive.'))),
      el('div', { class: 'stack' }, el('p', {}, t('Choose Google Sheets in a report or log view. Review the rows locally before sending.')),
        el('div', { class: 'row' }, el('a', { class: 'button', href: '/history' }, t('Browse reports')),
          el('a', { class: 'button', href: '/logs' }, t('Open log analysis'))))),
    el('section', { class: 'settings-database', 'aria-labelledby': 'local-database-title' },
      el('div', {}, el('h2', { id: 'local-database-title' }, t('Local database')),
        el('p', {}, t('Delete reports, comparisons and schedules on this device. Logs and downloaded files stay on disk.'))),
      el('div', { class: 'row' }, clear, status)));
}
