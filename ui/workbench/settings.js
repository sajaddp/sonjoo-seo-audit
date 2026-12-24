import { searchConsoleSettings } from './search-console.js';
import { api, confirmDeletion, el, pageHeader } from './core.js';

export function renderSettings(main) {
  const clear = el('button', { type: 'button', class: 'button danger' }, 'Clear local database');
  const status = el('p', { role: 'status' });
  clear.onclick = () => {
    status.textContent = '';
    confirmDeletion('Delete local data?',
      'This removes saved audits, comparisons, checklists, target phrases, crawl schedules and the temporary report. Log projects and downloaded files remain.',
      'Delete local data', async () => {
        await api('/api/database/clear', {
          method: 'POST', headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ confirm: true }),
        });
        try { sessionStorage.removeItem('sonjoo-completed-report'); } catch { /* Optional display state. */ }
        status.textContent = 'Local database cleared.';
      });
  };

  const theme = el('select', { id: 'settings-theme' },
    el('option', { value: 'system' }, 'System'), el('option', { value: 'light' }, 'Light'), el('option', { value: 'dark' }, 'Dark'));
  theme.value = document.documentElement.dataset.theme || 'system';
  main.append(pageHeader({ title: 'Settings' }), el('div', { class: 'workspace-settings' },
    el('section', { class: 'settings-appearance' },
      el('div', {}, el('h2', {}, el('label', { for: theme.id }, 'Appearance')),
        el('p', {}, 'System follows the theme on this device.')), theme),
    searchConsoleSettings(),
    el('section', { 'aria-labelledby': 'sheets-title' },
      el('div', {}, el('h2', { id: 'sheets-title' }, 'Google Sheets'),
        el('p', {}, 'Export audits or filtered log results to your Google Drive.')),
      el('div', { class: 'stack' }, el('p', {}, 'Choose Google Sheets in a report or log view. Review the rows locally before sending.'),
        el('div', { class: 'row' }, el('a', { class: 'button', href: '/history' }, 'Browse reports'),
          el('a', { class: 'button', href: '/logs' }, 'Open log analysis')))),
    el('section', { class: 'settings-database', 'aria-labelledby': 'local-database-title' },
      el('div', {}, el('h2', { id: 'local-database-title' }, 'Local database'),
        el('p', {}, 'Delete reports, comparisons and schedules on this device. Logs and downloaded files stay on disk.')),
      el('div', { class: 'row' }, clear, status))));
}
