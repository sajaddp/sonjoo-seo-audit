import { t } from './locale.js';
import { el, table } from './core.js';

const outcomes = {
  matched: 'Matched',
  missing: 'No match',
  invalid: 'Invalid expression',
  failed: 'Execution failed',
  unavailable: 'Source unavailable',
};

export function extractionStatus(status) {
  return Object.hasOwn(outcomes, status) ? outcomes[status] : t('Unavailable');
}

export function extractionEvidence(entries) {
  return table(['Rule', t('Source'), 'Outcome', 'Recorded values'], entries.map((entry) => {
    const values = Array.isArray(entry.values) ? entry.values : [];
    const recorded = (value) => el('span', { class: 'url-detail-extraction-value' }, value === '' ? '(empty value)' : value);
    return [
      entry.name,
      entry.source === 'rendered' ? 'Rendered HTML' : 'Original HTML',
      el('div', {}, extractionStatus(entry.status),
        entry.message && el('small', { class: 'url-detail-issue-stat' }, entry.message)),
      el('div', {},
        values.length === 1 ? recorded(values[0])
          : values.length > 1 ? el('ol', { class: 'url-detail-extraction-values' },
            values.map((value) => el('li', {}, recorded(value)))) : el('span', { class: 'muted' }, 'None recorded'),
        entry.truncated && el('small', { class: 'url-detail-issue-stat' }, 'Results limited')),
    ];
  }), { label: 'Recorded custom extraction' });
}
