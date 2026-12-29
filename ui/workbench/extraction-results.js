import { t } from './locale.js';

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
