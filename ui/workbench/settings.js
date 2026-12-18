import { searchConsoleSettings } from './search-console.js';
import { api, el, pageHeader } from './core.js';

export function renderSettings(main) {
  const clear = el('button', { type: 'button', class: 'button danger' }, 'Clear local database');
  const status = el('p', { role: 'status' });
  const cancel = el('button', { type: 'button', class: 'button' }, 'Cancel');
  const confirm = el('button', { type: 'submit', class: 'button danger' }, 'Delete local data');
  const error = el('p', { class: 'settings-clear-error', role: 'alert' });
  const form = el('form', { class: 'stack' },
    el('h2', { id: 'database-confirm-title' }, 'Delete local data?'),
    el('p', { id: 'database-confirm-description' },
      'Saved audits, comparisons, crawl schedules, and the latest temporary report will be deleted. This cannot be undone.'),
    error,
    el('div', { class: 'row settings-confirm-actions' }, cancel, confirm));
  const dialog = el('dialog', { class: 'panel settings-confirm',
    'aria-labelledby': 'database-confirm-title', 'aria-describedby': 'database-confirm-description' }, form);
  let clearing = false;
  clear.addEventListener('click', () => {
    error.textContent = '';
    status.textContent = '';
    dialog.showModal();
    cancel.focus();
  });
  cancel.addEventListener('click', () => { if (!clearing) dialog.close(); });
  dialog.addEventListener('cancel', (event) => { if (clearing) event.preventDefault(); });
  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (clearing) return;
    clearing = true;
    cancel.setAttribute('aria-disabled', 'true');
    confirm.setAttribute('aria-disabled', 'true');
    confirm.textContent = 'Deleting…';
    error.textContent = '';
    try {
      await api('/api/database/clear', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ confirm: true }),
      });
      try { sessionStorage.removeItem('sonjoo-completed-report'); } catch { /* Optional display state. */ }
      dialog.close();
      status.textContent = 'Local database cleared.';
    } catch (failure) {
      error.textContent = failure.message || 'Could not clear the local database. Try again.';
    } finally {
      clearing = false;
      cancel.removeAttribute('aria-disabled');
      confirm.removeAttribute('aria-disabled');
      confirm.textContent = 'Delete local data';
    }
  });

  const theme = el('select', { id: 'settings-theme' },
    el('option', { value: 'system' }, 'System'), el('option', { value: 'light' }, 'Light'), el('option', { value: 'dark' }, 'Dark'));
  theme.value = document.documentElement.dataset.theme || 'system';
  main.append(pageHeader({ title: 'Settings' }), searchConsoleSettings(),
    el('section', { class: 'panel row settings-appearance' },
      el('h2', {}, el('label', { for: theme.id }, 'Appearance')), theme),
    el('section', { class: 'panel stack settings-database', 'aria-labelledby': 'local-database-title' },
      el('h2', { id: 'local-database-title' }, 'Local database'),
      el('p', { class: 'muted' }, 'Delete saved audit reports, comparison history, and crawl schedules on this device.'),
      el('div', { class: 'row' }, clear, status)), dialog);
}
