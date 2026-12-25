import { api, el } from './core.js';
import { t } from './locale.js';
import { download } from './tools.js';

const presets = [
  ['Search intent', 'What is the visitor most likely trying to do?'],
  ['Directness', 'How directly does the page answer the visitor’s question?'],
  ['Specificity', 'Which concrete details make the content useful or too vague?'],
  ['Next action', 'Is the next action clear and relevant to the visitor?'],
];
const states = {
  supported: 'Model observation', review: 'Needs human review', insufficient: 'Insufficient evidence',
  not_applicable: 'Not applicable', unassessed: 'Unassessed',
};

function showReview(data) {
  const { plan, results } = data;
  return el('section', { class: 'stack' },
    el('div', { class: 'row' }, el('h3', {}, plan.provider, ' / ', plan.model),
      el('button', { type: 'button', onclick: () =>
        download('content-review.json', JSON.stringify(data, null, 2)) }, t('Download review JSON'))),
    el('small', {}, t('Preset version'), ' ', data.presetVersion, ' · ', t('Reserved tokens'), ' ', data.reservedTokens,
      ' · $', (data.reservedCents / 100).toFixed(2)),
    results.map(page => el('section', { class: 'stack' },
      el('h4', { dir: 'ltr' }, page.url),
      el('small', {}, page.source, page.origin && ' · ' + page.origin, page.limited && t(' · Truncated sample')),
      page.outputTruncated && el('p', {}, t('Model output was cut off. Shorten the questions and try again.')),
      page.error && el('p', { role: 'alert' }, t(page.error)),
      page.observations.map(row => el('div', {},
        el('strong', { dir: 'auto' }, plan.questions[row.id - 1]), ' · ', t(states[row.state]),
        row.answer && el('p', { dir: 'auto' }, row.answer),
        row.excerpt && el('blockquote', { dir: 'auto' }, row.excerpt))))));
}

export function promptReview(endpoint, selection) {
  const label = (name, control) => el('label', { class: 'field' }, t(name), control);
  const fields = (...items) => el('div', { class: 'investigation-filter-fields' }, items);
  const number = (value, max) => el('input', { type: 'number', required: true, min: 1, max, value });
  const enable = el('input', { type: 'checkbox' });
  const source = el('select', {}, el('option', { value: 'body' }, t('Visible body sample')),
    el('option', { value: 'extract' }, t('Custom extraction')));
  const name = el('input', { maxlength: 128, dir: 'auto' });
  const extraction = label('Extraction name', name);
  extraction.hidden = true;
  const load = el('button', { type: 'button' }, t('Preview filtered pages'));
  const previous = el('button', { type: 'button' }, t('Previous'));
  const next = el('button', { type: 'button' }, t('Next'));
  const range = el('span');
  const pagination = el('div', { class: 'row', hidden: true }, previous, range, next);
  const samples = el('div', { class: 'stack' });
  const questions = presets.map(([, question]) => el('textarea', { rows: 2, maxlength: 256, dir: 'auto' }, t(question)));
  const provider = el('select', {}, [['ollama', 'Ollama · 127.0.0.1'], ['openai', 'OpenAI'],
    ['gemini', 'Gemini'], ['anthropic', 'Anthropic']].map(([value, title]) => el('option', { value }, title)));
  const model = el('input', { required: true, dir: 'ltr', maxlength: 100, placeholder: 'llama3.2' });
  const requests = number(3, 10);
  const tokens = number(25000, 100000);
  const rate = number('', 100000);
  const cents = number(25, 10000);
  const consent = el('input', { type: 'checkbox', required: true });
  const permission = el('span');
  const external = el('fieldset', { class: 'stack', hidden: true, disabled: true },
    el('legend', {}, t('External processing')),
    el('p', {}, t('Enter the higher input or output price, rounded up. This is a spending estimate, not a billing guarantee.')),
    fields(label('USD per million tokens', rate), label('Maximum cost (US cents)', cents)),
    el('label', {}, consent, ' ', permission));
  const setup = el('p', { class: 'muted' });
  const start = el('button', { type: 'submit', class: 'button primary', disabled: true }, t('Review selected pages'));
  const cancel = el('button', { type: 'button', hidden: true }, t('Cancel'));
  const status = el('p', { role: 'status' });
  const output = el('div');
  const controls = el('fieldset', { class: 'stack', hidden: true, disabled: true },
    fields(label('Input source', source), extraction, load),
    samples, pagination,
    el('h3', {}, t('Questions · preset v1')),
    el('p', { class: 'muted' }, t('Edit any question or clear it to skip it. The model receives only these questions and each selected sample.')),
    el('div', { class: 'prompt-questions' }, questions.map((q, i) => label(presets[i][0], q))),
    fields(label('Provider', provider), label('Model', model), label('Request limit', requests), label('Token budget', tokens)),
    setup, external, el('div', { class: 'row' }, start));
  const form = el('form', { class: 'stack prompt-review' },
    el('p', {}, t('Review captured text without changing audit scores. Check quotes yourself. Results stay in this view unless downloaded.')),
    el('label', {}, enable, ' ', t('Enable AI review for this report')), controls, status, cancel, output);

  let active, offset = 0;
  const selected = new Set();
  function reset() {
    active?.abort();
    active = null;
    consent.checked = false;
    selected.clear();
    samples.replaceChildren();
    output.replaceChildren();
    pagination.hidden = start.disabled = cancel.hidden = true;
    controls.disabled = controls.hidden = !enable.checked;
    status.textContent = '';
    settings();
  }
  enable.onchange = reset;
  source.onchange = () => { extraction.hidden = source.value !== 'extract'; reset(); };
  name.oninput = reset;
  function settings() {
    const local = provider.value === 'ollama';
    external.disabled = external.hidden = local;
    model.placeholder = local ? 'llama3.2' : '';
    if (local) setup.replaceChildren(t('Use an installed local model. Ollama must be running on port 11434 with cloud features disabled.'));
    else setup.replaceChildren(t('Before starting Sonjoo, set'), ' ', el('code', {}, 'SONJOO_' + provider.value.toUpperCase() + '_API_KEY'));
    permission.textContent = t('I authorize sending the selected samples and questions to') + ' ' +
      provider.selectedOptions[0].textContent + ' / ' + model.value.trim() + ' (' + selected.size + ').';
    start.disabled = !selected.size || (!local && !consent.checked);
  }
  controls.oninput = event => {
    if (event.target !== consent) consent.checked = false;
    settings();
  };
  settings();
  async function preview(page) {
    reset();
    if (!extraction.hidden && !name.value.trim()) {
      status.textContent = t('Enter an extraction name.'); name.focus(); return;
    }
    const query = new URLSearchParams(selection());
    query.set('promptSource', extraction.hidden ? 'body' : 'extract:' + name.value.trim());
    query.set('limit', 10);
    query.set('offset', page);
    const task = active = new AbortController();
    status.textContent = t('Loading…');
    try {
      const data = await api(endpoint + '?' + query, { signal: task.signal });
      if (active !== task) return;
      offset = page;
      status.textContent = !data.rows.length ? t('No matching pages')
        : data.rows.some(row => row.text.trim()) ? ''
        : t('No samples available. Save text for content analysis or configure a matching extraction before crawling.');
      pagination.hidden = data.total <= 10;
      range.textContent = (offset + 1) + '–' + (offset + data.rows.length) + ' / ' + data.total;
      previous.disabled = !offset;
      next.disabled = offset + 10 >= data.total;
      for (const row of data.rows) {
        const check = el('input', { type: 'checkbox', disabled: !row.text.trim() });
        check.onchange = () => {
          if (check.checked) selected.add(row); else selected.delete(row);
          settings();
        };
        samples.append(el('div', {}, el('label', {}, check, ' ', el('bdi', { dir: 'ltr' }, row.url)),
          row.text.trim() ? el('details', {}, el('summary', {}, t('Inspect sample'), row.limited && t(' · Truncated sample')),
            el('p', { dir: 'auto' }, row.text)) : el('small', {}, ' · ', t('No captured value'))));
      }
    } catch (error) {
      if (active === task) status.textContent = error.message;
    } finally { if (active === task) active = null; }
  }
  load.onclick = () => preview(0);
  previous.onclick = () => preview(offset - 10);
  next.onclick = () => preview(offset + 10);
  cancel.onclick = () => { reset(); status.textContent = t('Review cancelled.'); };
  form.onsubmit = async event => {
    event.preventDefault();
    if (active || !enable.checked || start.disabled) return;
    const plan = {
      audit: endpoint, provider: provider.value, model: model.value.trim(),
      questions: questions.map(q => q.value.trim()).filter(Boolean),
      requestLimit: requests.valueAsNumber, tokenLimit: tokens.valueAsNumber,
      ratePerMillion: external.hidden ? 0 : rate.valueAsNumber, costCents: external.hidden ? 0 : cents.valueAsNumber,
    };
    const task = active = new AbortController();
    const body = JSON.stringify({ action: 'prompt', enabled: true, plan, pages: [...selected],
      consent: !external.hidden && consent.checked ? plan.provider + '/' + plan.model : null });
    controls.disabled = true;
    cancel.hidden = false;
    status.textContent = t('Reviewing selected pages…');
    output.replaceChildren();
    try {
      const data = await api('/api/measurements', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body, signal: task.signal });
      if (active !== task) return;
      output.replaceChildren(showReview(data));
      const unassessed = data.results.some(page => page.observations.some(row => row.state === 'unassessed'));
      status.textContent = data.results.at(-1)?.error ? t('Review stopped. Check the last result.')
        : unassessed ? t('Some answers could not be assessed. Review the results below.') : t('Review complete.');
    } catch (error) {
      if (active === task) status.textContent = error.message;
    } finally {
      if (active === task) {
        active = null;
        controls.disabled = consent.checked = false;
        cancel.hidden = true;
        settings();
      }
    }
  };
  return { form, reset };
}
