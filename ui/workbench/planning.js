import { affectedReach, el, repairName } from './core.js';
import { t } from './locale.js';

const efforts = ['Small', 'Medium', 'Large', 'Unknown'];
const bandLabel = key => t(key === 'Medium' ? 'Medium effort' : key);
const impacts = ['Critical', 'High', 'Moderate', 'Limited', 'Verify first'];

export function impact(fix) {
  if (fix.reviewState === 'needs-verification' || !['fail','warn'].includes(fix.status)) return 'Verify first';
  if (fix.priorityReason) return 'Critical';
  const broad = fix.affectedUrls > 1 || fix.targetScope === 'site';
  if (fix.status === 'fail') return broad ? 'High' : 'Moderate';
  return broad ? 'Moderate' : 'Limited';
}

export function effort(fix, overrides) {
  if (overrides.has(fix.ruleId)) return overrides.get(fix.ruleId);
  if (impact(fix) === 'Verify first') return 'Unknown';
  if (fix.ruleId === 'security-https') return 'Large';
  if (fix.sharedCause || fix.hypothesis || fix.affectedRuleIds?.length > 1) return 'Medium';
  if (fix.affectedUrls === 1 && /^core-(title|description)-/.test(fix.ruleId)) return 'Small';
  return 'Unknown';
}

export function repairMatrix(fixes, overrides, fixHash, findingHash) {
  const panel = el('details', { class: 'repair-matrix' }, el('summary', {}, t('Impact and effort')));
  const content = el('div', { class: 'stack' });
  const blockers = fixes.filter(f => impact(f) === 'Critical');
  const cell = (fix) => impact(fix) + ' · ' + effort(fix, overrides);
  let rows = fixes;
  let filter = '';
  let offset = 0;
  if (blockers.length) panel.append(el('div', { class: 'report-snapshot-note' }, t('Critical'), ' · ',
      blockers.map(f => el('p', {}, el('a', { href: fixHash(f.ruleId) }, t(repairName(f))), ' · ', t(f.priorityReason)))));
  panel.append(el('p', { class: 'muted' }, t('Select a count to see repairs. Estimates apply only to this open report.')), content,
    el('details', {}, el('summary', {}, t('How estimates work')),
      el('p', {}, t('Access and safety blockers are critical. Wider reach raises impact. Verify uncertain findings first.')),
      el('p', {}, t('Small for a single metadata edit, medium for a shared fix, large for a migration. These estimates do not predict traffic or delivery time.'))));
  panel.ontoggle = () => { if (panel.open) render(); };
  function render() {
    const counts = new Map();
    for (const fix of rows) counts.set(cell(fix), (counts.get(cell(fix)) ?? 0) + 1);
    const matches = filter ? rows.filter(f => cell(f) === filter) : rows;
    const size = 10;
    if (offset >= matches.length) offset = 0;
    function select(key) {
      filter = filter === key ? '' : key;
      offset = 0;
      render();
      content.querySelector('[role=status]').focus();
    }
    const grid = el('table', {}, el('thead', {}, el('tr', {},
      el('th', { scope: 'col' }, t('Impact / Effort')), efforts.map(e => el('th', { scope: 'col' }, bandLabel(e))))),
      el('tbody', {}, impacts.map(i => el('tr', {}, el('th', { scope: 'row' }, t(i)), efforts.map(e => {
        const key = i + ' · ' + e;
        const count = counts.get(key);
        return el('td', {}, count ? el('button', { type: 'button', 'aria-pressed': filter === key,
          'aria-label': t(i) + ' · ' + bandLabel(e) + ' · ' + count, onclick: () => select(key) }, count) : '—');
      })))));
    const list = matches.slice(offset, offset + size).map(fix => {
      const control = el('select', { dataset: { estimate: fix.ruleId }, 'aria-label': t('Estimated effort') + ' · ' + t(repairName(fix)) },
        el('option', { value: '' }, t('Automatic')), efforts.map(e => el('option', { value: e }, bandLabel(e))));
      control.value = overrides.get(fix.ruleId) ?? '';
      control.onchange = () => {
        if (control.value) overrides.set(fix.ruleId, control.value);
        else overrides.delete(fix.ruleId);
        render();
        (content.querySelector('[data-estimate="' + CSS.escape(fix.ruleId) + '"]') ?? content.querySelector('[role=status]')).focus();
      };
      return el('div', { class: 'repair-plan-row' }, el('div', {},
        el('a', { href: fixHash(fix.ruleId) }, t(repairName(fix))), ' · ', t(impact(fix)), ' · ', bandLabel(effort(fix, overrides)),
        el('p', {}, t(fix.status === 'fail' ? 'Failed' : fix.status === 'warn' ? 'Warning' : 'Needs verification'),
          ' · ', affectedReach(fix), fix.sharedCause && ' · ' + fix.sharedCause.kind),
        (fix.affectedRuleIds ?? [fix.ruleId]).map(id => el('a', { href: findingHash(id) }, id, ' '))),
        el('label', {}, t('Estimated effort'), control));
    });
    content.replaceChildren(el('div', { class: 'matrix-scroll' }, grid),
      el('div', { class: 'row' }, el('strong', { tabindex: '-1', role: 'status' },
        (filter ? filter.split(' · ').map(bandLabel).join(' · ') + ' · ' : '') + matches.length + ' / ' + rows.length),
        filter && el('button', { type: 'button', onclick: () => select('') }, t('Show all'))), ...list);
    if (matches.length > size) content.append(
      el('div', { class: 'row' }, [-1, 1].map(step => el('button', {
        type: 'button', disabled: step < 0 ? !offset : offset + size >= matches.length,
        onclick: () => { offset += step * size; render(); content.querySelector('[role=status]').focus(); },
      }, t(step < 0 ? 'Previous' : 'Next'))), (offset + 1) + '–' + Math.min(matches.length, offset + size)));
  }
  return { panel, update(next) { rows = next; filter = ''; offset = 0; if (panel.open) render(); } };
}

// Citations keep the scope explicit. Do not interpret arbitrary prose as measured evidence.
export function citations(result, entries, fixes, overrides) {
  const values = new Map();
  const add = (key, value, unit = '') => {
    if (Number.isFinite(value) || (unit === 'effort' && value !== 'Unknown')) values.set(key, { value, unit });
  };
  const measured = result.coverage?.measured ?? result.crawledPages;
  add('pages', measured);
  if (result.coverage?.attempted > 0 && Number.isFinite(result.coverage.measured)) {
    add('coverage', 100 * measured / result.coverage.attempted, '%');
  }
  if (result.categoryResults?.length) {
    add('failed rules', entries.filter(e => e.status === 'fail').length);
    add('warning rules', entries.filter(e => e.status === 'warn').length);
  }
  if (result.page) {
    for (const { id, row } of entries) add(id + ' response', row.details?.responseTimeMs, 'ms');
  }
  for (const fix of fixes) {
    values.set(fix.ruleId, {});
    add(fix.ruleId + ' affected', fix.affectedUrls);
    add(fix.ruleId + ' effort', effort(fix, overrides), 'effort');
  }
  return values;
}

function citationText(key, { value, unit }) {
  if (value == null) return '[' + key + ']';
  return '[' + key + ': ' + (unit === '%' ? +value.toFixed(2) : value) + (unit === 'effort' ? '' : unit) + ']';
}

export function reviewNarrative(text, values) {
  const issues = [];
  const prose = text.replace(/\[([^\[\]\n]+)\]/g, (passage, body) => {
    const colon = body.indexOf(':');
    const key = (colon === -1 ? body : body.slice(0, colon)).trim();
    const claim = colon === -1 ? '' : body.slice(colon + 1).trim();
    const source = values.get(key);
    const number = claim.match(/^(\d+(?:\.\d+)?)\s*(%|ms|s)?$/);
    if (!source) {
      issues.push([passage, /^[\w-]+$/.test(key) && colon < 0 ? 'Missing action ID' : 'Unverifiable']);
    } else if (source.value == null && colon === -1) {
      return '';
    } else if (source.unit === 'effort' && efforts.includes(claim)) {
      if (source.value !== claim) issues.push([passage, 'Contradiction', citationText(key, source)]);
    } else if (number && (source.unit === (number[2] ?? '') || source.unit === 'ms' && number[2] === 's')) {
      const expected = source.value / (number[2] === 's' ? 1000 : 1);
      const precision = number[1].split('.')[1]?.length ?? 0;
      const tolerance = source.unit ? Math.min(.5 * 10 ** -precision, source.unit === '%' ? .5 : number[2] === 's' ? .05 : .5) : 0;
      if (Math.abs(expected - Number(number[1])) > tolerance + 1e-10)
        issues.push([passage, 'Contradiction', citationText(key, source)]);
    } else issues.push([passage, 'Unverifiable', citationText(key, source)]);
    return '';
  });
  const passages = text.split('\n');
  for (const [index, line] of prose.split('\n').entries()) {
    if (/\p{N}|\[|\]|\b(forecast|predict|will|guarantee)\b/iu.test(line)) issues.push([passages[index].trim(), 'Unverifiable']);
  }
  return issues;
}

export function narrativeEditor(citations) {
  let values;
  const draft = el('textarea', { dir: 'auto', rows: 4, maxlength: 3000, id: 'pdf-narrative' });
  const result = el('div', { role: 'status' });
  const reviewed = el('input', { type: 'checkbox' });
  const accept = el('label', { class: 'pdf-choice', hidden: true }, reviewed, t('I reviewed these statements.'));
  const insert = el('select', { 'aria-label': t('Insert evidence') });
  function refresh() {
    values = citations();
    insert.replaceChildren(el('option', { value: '' }, t('Insert evidence')),
      ...[...values].map(([key, source]) => el('option', {}, citationText(key, source))));
    reviewed.checked = false;
    check();
  }
  function check() {
    const issues = reviewNarrative(draft.value, values);
    accept.hidden = !issues.length;
    result.replaceChildren(...issues.map(([text, reason, source]) =>
      el('p', {}, el('strong', {}, t(reason)), ' · ', el('bdi', {}, text), source && ' · ' + t('Audit evidence') + ' ' + source)));
    return !issues.length || reviewed.checked;
  }
  draft.oninput = () => { reviewed.checked = false; check(); };
  insert.onchange = () => {
    if (!insert.value || draft.value.length + insert.value.length > draft.maxLength) return;
    draft.setRangeText(insert.value, draft.selectionStart, draft.selectionEnd, 'end');
    insert.value = '';
    draft.dispatchEvent(new Event('input', { bubbles: true }));
    draft.focus();
  };
  return {
    element: el('details', { class: 'pdf-narrative' }, el('summary', {}, t('Custom summary or repair plan')),
      el('div', { class: 'field' }, el('label', { for: draft.id }, t('Report text')),
        el('p', { class: 'muted' }, t('Only bracketed citations are checked. Review prose and remove private information before exporting.')),
        insert, draft, result, accept)),
    draft, check, refresh,
  };
}
