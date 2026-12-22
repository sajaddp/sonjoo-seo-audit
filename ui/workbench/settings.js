import { searchConsoleSettings } from './search-console.js';
import { api, confirmDeletion, el, pageHeader } from './core.js';

export function renderSettings(main) {
  const clear = el('button', { type: 'button', class: 'button danger' }, 'Clear local database');
  const status = el('p', { role: 'status' });
  clear.onclick = () => {
    status.textContent = '';
    confirmDeletion('Delete local data?',
      'This removes saved audits, comparisons, crawl schedules and the temporary report. Log projects and downloaded files remain.',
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
  main.append(pageHeader({ title: 'Settings' }),
    el('section', { class: 'panel row settings-appearance' },
      el('h2', {}, el('label', { for: theme.id }, 'Appearance')), theme),
    searchConsoleSettings(),
    el('section', { class: 'panel stack settings-database', 'aria-labelledby': 'local-database-title' },
      el('h2', { id: 'local-database-title' }, 'Local database'),
      el('p', { class: 'muted' }, 'Delete saved audit reports, comparison history, and crawl schedules on this device.'),
      el('div', { class: 'row' }, clear, status)));
}
