import { t } from './locale.js';
import { api, el } from './core.js';
import { extractionStatus } from './extraction-results.js';

const methods = [['css', 'CSS selector'], ['xpath', 'XPath'], ['regex', 'Regular expression'],
  ['json', 'JSON path'], ['json-ld', 'JSON-LD path'], ['javascript', 'Isolated JavaScript']];
const maxRules = 100;
const examples = { javascript: 'return html.match(/SKU-[0-9]+/g)', css: 'h1, .product-name', xpath: '//h1', regex: 'SKU: ([A-Z0-9-]+)', json: '/products/*/sku', 'json-ld': '/@graph/*/name' };

const field = (label, input) => el('label', { class: 'field profile-field' },
  el('span', { class: 'label' }, label), input);
const action = (label, onClick) => el('button', { type: 'button', class: 'button', onClick }, label);
const disclosure = (label, ...children) => el('details', { class: 'run-disclosure' },
  el('summary', {}, el('span', {}, label)), el('div', { class: 'run-disclosure-body profile-section' }, ...children));
const text = (value, options = {}) => el('input', { type: 'text', value, ...options });

function select(options, selected) {
  const control = el('select', {}, options.map(([value, name]) => el('option', { value }, name)));
  if (options.some(([value]) => value === selected)) control.value = selected;
  return control;
}

function ruleEditor(rule, site, network, remove) {
  const name = text(rule.name ?? '', { required: true, maxlength: 100 });
  const method = select(methods, rule.method ?? 'css');
  const expression = text(rule.expression ?? rule.selector ?? '', {
    required: true, maxlength: 1024, spellcheck: 'false',
  });
  const source = select([['original', 'Original HTML'], ['rendered', 'Rendered HTML']], rule.source);
  const output = select([['text', 'Text'], ['attribute', 'Attribute'], ['html', 'HTML fragment'], ['json', 'JSON value']],
    rule.output ?? (rule.attribute ? 'attribute' : 'text'));
  const attribute = text(rule.attribute ?? '', { maxlength: 128, spellcheck: 'false' });
  const attributeField = field('Attribute name', attribute);
  const outputField = field('Extract', output);
  const group = el('input', { type: 'number', min: 0, step: 1, value: rule.group ?? 0 });
  const groupField = field('Capture group (0 for the full match)', group);
  const multiple = el('input', { type: 'checkbox' });
  multiple.checked = Boolean(rule.multiple);
  const maxMatches = el('input', { type: 'number', min: 2, max: 100, step: 1, value: rule.max_matches ?? 20, required: true });
  const maxField = field('Maximum matches (2–100)', maxMatches);
  const dataHint = el('p', { class: 'muted' });
  const advanced = disclosure('Advanced options',
    el('div', { class: 'profile-grid' }, field('HTML source', source), outputField, attributeField, groupField),
    el('label', { class: 'run-toggle' }, multiple, el('strong', {}, 'Keep multiple matches')), maxField,
    el('p', { class: 'muted' }, 'Rendered HTML is available when Chromium rendering is enabled and succeeds.'));
  const sample = el('textarea', { rows: 4, maxlength: 2 * 1024 * 1024, spellcheck: 'false', autocomplete: 'off',
    placeholder: '<h1>Sample product</h1>' });
  const status = el('p', { class: 'profile-extraction-status', role: 'status' });
  const values = el('ol', { class: 'profile-extraction-values', hidden: true });
  const inspectAll = () => !multiple.checked && ['css', 'xpath'].includes(method.value);
  const test = action('Run test', () => runTest(false, false, inspectAll()));
  const origin = new URL(site).origin;
  const target = text('', { placeholder: origin + '/page', spellcheck: 'false', autocomplete: 'off' });
  const fetchPage = action('Preview URL', () => runTest(true, false, inspectAll()));
  const sampleHint = el('p', { class: 'muted' });
  const picker = el('div', { class: 'extraction-picker', role: 'group', 'aria-label': 'Page elements', hidden: true });
  const pickSample = action('Pick from sample', () => runTest(false, true));
  const pickUrl = action('Pick from URL', () => runTest(true, true));
  const preview = disclosure('Test rule',
    el('div', { class: 'profile-grid extraction-tests' },
      el('div', { class: 'stack' }, field('Sample HTML', sample), sampleHint, test, pickSample),
      el('div', { class: 'stack' }, field('Page URL', target),
        el('p', { class: 'muted' }, 'Preview URL contacts this site and checks robots.txt. Only preview pages you are authorized to access.'),
        fetchPage, pickUrl)),
    picker, status, values);
  const removeButton = action('Remove rule', () => {
    pending?.abort();
    remove();
  });
  const label = el('span');
  const kind = el('small', { class: 'muted' });
  const element = el('details', { class: 'run-disclosure profile-extraction-rule' },
    el('summary', {}, el('span', { class: 'profile-extraction-label' }, label, kind)),
    el('div', { class: 'run-disclosure-body profile-section' },
      el('div', { class: 'profile-grid' }, field('Rule name', name), field('Match using', method)),
      field('Expression', expression), dataHint, advanced, preview, el('div', { class: 'row' }, removeButton)));
  let pending;

  function value() {
    return { name: name.value.trim(), multiple: multiple.checked,
      ...(multiple.checked ? { max_matches: Number(maxMatches.value) } : {}),
      method: method.value, expression: expression.value, source: source.value,
      ...(method.value === 'regex' ? { group: Number(group.value) } : {
        output: output.value, ...(output.value === 'attribute' ? { attribute: attribute.value.trim() } : {}),
      }) };
  }

  function sync() {
    const regex = method.value === 'regex';
    pickSample.hidden = pickUrl.hidden = !['css', 'xpath'].includes(method.value);
    const script = method.value === 'javascript';
    const structured = method.value === 'json' || method.value === 'json-ld';
    dataHint.hidden = !structured && !script;
    dataHint.textContent = script ? 'Runs in isolation on the html string. Return a string, an array of strings or null. Script text is recorded in reports. Never include secrets.' : 'Enter a JSON Pointer for ' + (method.value === 'json-ld' ? 'application/ld+json' : 'application/json')
      + ' scripts. Use /* for each item in an array.';
    for (const option of output.options) {
      option.disabled = option.value !== 'text' && (structured !== (option.value === 'json'));
    }
    if (output.selectedOptions[0]?.disabled) output.value = 'text';
    maxField.hidden = maxMatches.disabled = !multiple.checked;
    if (script) output.value = 'text';
    const takesAttribute = !regex && output.value === 'attribute';
    outputField.hidden = output.disabled = regex || script;
    groupField.hidden = group.disabled = !regex;
    attributeField.hidden = attribute.disabled = !takesAttribute;
    attribute.required = takesAttribute;
    expression.placeholder = examples[method.value];
    sampleHint.textContent = source.value === 'rendered'
      ? 'Paste the rendered HTML. The sample is used once for this test.'
      : 'Paste the original HTML. The sample is used once for this test.';
    label.textContent = name.value.trim() || 'New extraction rule';
    kind.textContent = methods.find(([value]) => value === method.value)?.[1];
    removeButton.setAttribute('aria-label', name.value.trim() ? `Remove rule ${name.value.trim()}` : 'Remove rule');
  }

  function clearTest() {
    pending?.abort();
    pending = undefined;
    test.removeAttribute('aria-disabled');
    fetchPage.removeAttribute('aria-disabled');
    picker.hidden = true;
    picker.replaceChildren();
    values.replaceChildren();
    values.hidden = true;
    status.textContent = '';
  }

  function reveal(event) {
    element.open = true;
    if (advanced.contains(event.currentTarget)) advanced.open = true;
  }

  async function runTest(remote, picking = false, inspect = false, snapshot) {
    if (pending) return;
    for (const control of picking ? [] : inspect ? [expression, attribute] : [name, expression, attribute, group, maxMatches]) if (!control.reportValidity()) return;
    if (remote && !target.value.trim()) {
      status.textContent = 'Enter a page URL on this site.';
      target.focus();
      return;
    }
    if (!remote && !sample.value.trim()) {
      status.textContent = 'Paste sample HTML to test this rule.';
      sample.focus();
      return;
    }
    clearTest();
    const request = new AbortController();
    pending = request;
    test.setAttribute('aria-disabled', 'true');
    fetchPage.setAttribute('aria-disabled', 'true');
    status.textContent = 'Testing extraction rule…';
    try {
      const input = snapshot ? { snapshot } : remote
        ? { url: target.value.trim(), site: origin, networkProfile: network() || undefined }
        : { html: sample.value };
      const result = await api('/api/extraction/preview', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ ...input, ...(picking && { picker: true }), rule: picking
          ? { name: 'Preview', source: source.value, expression: 'body', method: 'css' }
          : inspect ? { ...value(), name: name.value.trim() || 'Preview', multiple: true, max_matches: 100 } : value() }), signal: request.signal,
      });
      if (pending !== request) return;
      if (picking) {
        const items = result.items ?? [];
        status.textContent = items.length
          ? 'Select an element in the text preview to test its expression.' + (result.limited ? ' Only the first elements are shown.' : '')
          : result.message || 'No visible text elements found.';
        picker.replaceChildren(...items.map(item => {
          const choice = action(item.label, () => {
            expression.value = item[method.value];
            expression.dispatchEvent(new Event('input', { bubbles: true }));
            expression.focus();
            runTest(remote, false, true, result.snapshot);
          });
          choice.dataset.tag = item.tag;
          choice.prepend(el('small', { class: 'muted' }, item.tag));
          return choice;
        }));
        picker.hidden = !items.length;
        return;
      }
      const matches = Array.isArray(result.values) ? result.values : [];
      status.textContent = [
        result.status === 'matched' ? `${matches.length} ${matches.length === 1 ? 'match' : 'matches'}` : extractionStatus(result.status),
        inspect && !multiple.checked && matches.length > 1 ? 'Only the first value will be saved unless you enable Keep multiple matches' : '',
        result.source === 'rendered' ? 'Rendered HTML' : 'Original HTML', result.message, result.truncated ? 'The result reached a size limit.' : '',
      ].filter(Boolean).join('. ');
      values.replaceChildren(...matches.map((match) => el('li', {}, el('pre', {}, match === '' ? '(empty value)' : String(match)))));
      values.hidden = !matches.length;
    } catch (error) {
      if (pending === request) status.textContent = error.message;
    } finally {
      if (pending === request) {
        pending = undefined;
        test.removeAttribute('aria-disabled');
        fetchPage.removeAttribute('aria-disabled');
      }
    }
  }

  for (const control of [name, method, expression, source, output, attribute, group, multiple, maxMatches]) {
    control.addEventListener('input', () => { sync(); clearTest(); });
    control.addEventListener('invalid', reveal);
  }
  target.addEventListener('input', clearTest);
  sample.addEventListener('input', clearTest);
  sync();
  return { element, value, focus: () => { element.open = true; name.focus(); } };
}

export function extractionProfile(site, initial = [], network) {
  const rows = [];
  const list = el('div', { class: 'profile-extraction-rules' });
  const add = action('Add extraction rule', () => append({}, true));
  const title = el('span');
  const empty = el('p', { class: 'muted' }, 'Add a rule to collect a value from every checked page.');
  const limit = el('p', { class: 'muted', hidden: true }, `This profile has reached the ${maxRules}-rule limit.`);
  const element = disclosure(title, empty, list, el('div', { class: 'row' }, add), limit);
  element.addEventListener('invalid', () => { element.open = true; }, true);

  function update() {
    title.textContent = rows.length ? `Custom extraction (${rows.length})` : t('Custom extraction');
    empty.hidden = rows.length > 0;
    add.disabled = rows.length >= maxRules;
    limit.hidden = !add.disabled;
  }

  function append(rule, focus = false) {
    const editor = ruleEditor(rule, site, network, () => {
      const index = rows.indexOf(editor);
      rows.splice(index, 1);
      editor.element.remove();
      update();
      const next = rows[index] ?? rows.at(-1);
      if (next) next.element.querySelector('summary').focus();
      else add.focus();
    });
    rows.push(editor);
    list.append(editor.element);
    update();
    if (focus) editor.focus();
  }

  for (const rule of initial) append(rule);
  update();
  return { element, rules: () => rows.map((row) => row.value()) };
}
