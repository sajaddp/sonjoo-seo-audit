import { api, el } from './core.js';
import { isolateLtr, t } from './locale.js';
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
      plan.provider === 'chatgpt' ? [' · ', usageLink()] : ' · $' + (data.reservedCents / 100).toFixed(2)),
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

const providers = {
  ollama: ['Ollama', 'https://ollama.com/download'],
  lmstudio: ['LM Studio'],
  chatgpt: ['ChatGPT'],
  openai: ['OpenAI', 'https://platform.openai.com/api-keys', 'https://openai.com/api/pricing/'],
  gemini: ['Gemini', 'https://aistudio.google.com/apikey', 'https://ai.google.dev/gemini-api/docs/pricing'],
  anthropic: ['Claude (Anthropic)', 'https://console.anthropic.com/settings/keys', 'https://www.anthropic.com/pricing'],
};
const lmHelp = 'Run the review on this computer without an API key. In LM Studio, load a text model and start the local server in Developer on port 1234. Only loaded text models appear here.';
const planHelp = 'Reviews use your ChatGPT plan allowance. No API key is needed. The token budget is an estimate.';
const usageLink = () => el('a', { href: 'https://chatgpt.com/settings/usage', target: '_blank', rel: 'noopener noreferrer' }, t('Manage ChatGPT usage'));
const accountName = index => index === null ? t('ChatGPT access token') : t('ChatGPT account {number}', { number: index + 1 });
const providerSelect = (manual = false) => el('select', {}, Object.entries(providers)
  .filter(([value]) => manual || value !== 'openai')
  .map(([value, [name]]) => el('option', { value, hidden: manual && value === 'chatgpt' },
    value === 'ollama' ? t('Ollama on this computer') : value === 'chatgpt' ? 'ChatGPT / OpenAI'
      : value === 'openai' ? 'OpenAI API' : name)));
const setupRequest = (action, data) => api('/api/measurements', {
  method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ action, ...data }),
});
const label = (name, control) => el('label', { class: 'field' }, t(name), control);
const priceInput = () => el('input', { type: 'number', required: true, min: 1, max: 100000 });
const setupLink = () => el('a', { href: '/settings#ai', target: '_blank', rel: 'noopener' }, t('Set up AI'));

export function aiSettings() {
  let connection;
  const provider = providerSelect();
  const method = el('select', {},
    el('option', { value: 'account' }, t('Sign in with ChatGPT')),
    el('option', { value: 'token' }, t('ChatGPT access token')),
    el('option', { value: 'api' }, t('OpenAI API key (separate billing)')));
  const methodField = label('Connection method', method);
  const selectedProvider = () => provider.value === 'chatgpt' && method.value === 'api' ? 'openai' : provider.value;
  const key = el('input', { type: 'password', autocomplete: 'off', dir: 'ltr', maxlength: 4096, spellcheck: false });
  const keyLabel = el('span');
  const keyField = el('label', { class: 'field' }, keyLabel, key);
  const account = el('select');
  const accountField = label('ChatGPT', account);
  const usage = el('p', {}, t(planHelp), ' ', usageLink());
  const help = el('p', { class: 'muted' });
  const connect = el('button', { type: 'submit', class: 'button primary' }, t('Connect'));
  const login = el('div', { class: 'stack' }, label('Provider', provider), methodField, keyField, accountField, help,
    el('div', { class: 'row' }, connect));
  const model = el('select', { disabled: true, required: true, dir: 'ltr' });
  const rate = priceInput();
  rate.disabled = true;
  const pricing = el('a', { target: '_blank', rel: 'noopener noreferrer' }, t('Model pricing'));
  const costs = el('div', { class: 'stack' }, label('USD per million tokens', rate),
    el('p', { class: 'muted' }, t('Enter the higher input or output price, rounded up. This is a spending estimate, not a billing guarantee.'), ' ', pricing));
  const save = el('button', { type: 'submit', class: 'button primary' }, t('Use this model'));
  const disconnect = el('button', { type: 'button' }, t('Disconnect'));
  const choices = el('div', { class: 'stack', hidden: true }, usage, label('Model', model), costs,
    el('div', { class: 'row' }, save, disconnect));
  const next = el('div', { class: 'stack', hidden: true },
    el('p', {}, t('Already saved page text? Open that report. Otherwise, start a new website crawl.')),
    el('div', { class: 'row' }, el('a', { href: '/run?mode=crawl', class: 'button' }, t('New audit')),
      el('a', { href: '/history' }, t('Browse reports'))));
  const status = el('p', { role: 'status' });
  const controls = el('fieldset', { class: 'stack' }, login, choices);
  const form = el('form', { class: 'stack', autocomplete: 'off' }, status, controls, next);
  const section = el('section', { id: 'ai', 'aria-labelledby': 'ai-title' },
    el('div', { class: 'stack' }, el('h2', { id: 'ai-title' }, t('AI content review')),
      el('p', {}, t('Find conflicting answers across pages. Ask “How long do customers have to return an order?” and compare quotes from the product and returns pages.')),
      el('ol', {},
        el('li', {}, t('In “{crawl}”, enable “{save}” before starting.', {
          crawl: t('Website crawl'), save: t('Save text for content analysis'),
        })),
        el('li', {}, t('In the report, open {pages} → {review} and select the pages to compare.', {
          pages: t('Pages'), review: t('AI content review'),
        }))),
      el('p', { class: 'muted' }, t('Connecting only lists models. Page text is sent to the model when you start a review.')),
      el('p', {}, el('a', { href: 'https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/',
        target: '_blank', rel: 'noopener noreferrer' }, t('Run audits from an AI assistant using MCP')))), form);

  const connectionName = () => connection.chatgpt ? accountName(connection.chatgpt.index) : providers[connection.provider][0];
  const signingIn = () => provider.value === 'chatgpt' && method.value === 'account';
  async function describe() {
    const local = provider.value === 'ollama';
    const [name, url, pricing] = providers[selectedProvider()];
    methodField.hidden = provider.value !== 'chatgpt';
    const token = !methodField.hidden && method.value === 'token';
    key.value = '';
    key.maxLength = token ? 16384 : 4096;
    key.required = token;
    keyLabel.textContent = t(token ? 'ChatGPT access token' : 'API key');
    keyField.hidden = key.disabled = !pricing && !token;
    accountField.hidden = true;
    connect.disabled = false;
    connect.textContent = t('Connect');
    if (provider.value === 'lmstudio') {
      help.textContent = t(lmHelp);
      return;
    }
    if (token) {
      help.textContent = t('Enter a short-lived OAuth token authorized for ChatGPT plan usage. If you have no token, choose “{signIn}”. Never enter a browser cookie or refresh token.', { signIn: t('Sign in with ChatGPT') });
      return;
    }
    if (signingIn()) {
      connect.textContent = t('Continue with ChatGPT');
      help.textContent = t(planHelp);
      connect.disabled = true;
      try {
        const count = await setupRequest('prompt-accounts');
        if (!signingIn()) return;
        account.replaceChildren(...Array.from({ length: count }, (_, i) => el('option', { value: i }, accountName(i))),
          el('option', { value: '' }, t('Use another ChatGPT account')));
        accountField.hidden = !count;
        connect.disabled = false;
      } catch (error) {
        if (signingIn()) status.textContent = error.message;
      }
      return;
    }
    help.replaceChildren(el('a', { href: url, target: '_blank', rel: 'noopener noreferrer' },
      local ? t('Download Ollama') : t('Get API key for {provider}', { provider: name })), ' · ',
      local ? t('Start Ollama with cloud features off and install a local model. No API key needed.')
        : t('Paste your API key or leave blank to use a server key. Sonjoo keeps it in memory until you disconnect or quit.'));
  }
  provider.onchange = method.onchange = event => {
    if (event.target === provider) method.value = 'account';
    describe();
    status.textContent = t('Not connected');
  };
  model.onchange = () => {
    rate.value = model.value === connection.model ? connection.ratePerMillion : '';
    next.hidden = true;
    status.textContent = connectionName() + ' · ' + t('Choose a model to finish setup.');
  };
  async function update(action, data) {
    controls.disabled = true;
    status.textContent = t('Loading…');
    try {
      const response = await setupRequest(action, data);
      if (response?.authorizationUrl) {
        location.assign(response.authorizationUrl);
        return;
      }
      connection = response;
      key.disabled = true;
      const metered = Boolean(providers[connection?.provider]?.[2]);
      usage.hidden = connection?.provider !== 'chatgpt';
      login.hidden = Boolean(connection);
      choices.hidden = !connection;
      model.disabled = !connection;
      rate.disabled = costs.hidden = !metered;
      next.hidden = !connection?.model;
      if (connection) {
        const name = connectionName();
        model.replaceChildren(el('option', { value: '' }, t('Choose a model')),
          ...connection.models.map(id => el('option', { value: id }, connection.chatgpt?.labels[id] || id)));
        if (connection.models.length === 1) model.value = connection.models[0];
        if (connection.model) model.value = connection.model;
        if (metered) pricing.href = providers[connection.provider][2];
        rate.value = connection.ratePerMillion || '';
        status.textContent = connection.model ? t('Ready for review') + ' · ' + name + ' / ' + connection.model
          : name + ' · ' + t('Choose a model to finish setup.');
      } else {
        status.textContent = t('Not connected');
        describe();
      }
    } catch (error) {
      if (action === 'prompt-disconnect') await update('prompt-status');
      status.textContent = error.message;
    } finally {
      controls.disabled = false;
    }
  }
  form.onsubmit = event => {
    event.preventDefault();
    if (connection) {
      update('prompt-select', { connectionId: connection.connectionId, model: model.value, ratePerMillion: rate.valueAsNumber });
    } else {
      const target = selectedProvider();
      if (target !== 'chatgpt') {
        update('prompt-connect', { provider: target, apiKey: key.value });
      } else if (method.value === 'token') {
        update('prompt-connect', { provider: target, accessToken: key.value.trim() });
      } else {
        update('prompt-connect', { provider: target, account: account.value === '' ? null : Number(account.value) });
      }
      key.value = '';
    }
  };
  disconnect.onclick = () => update('prompt-disconnect');
  describe();
  update('prompt-status').then(() => {
    const outcome = new URLSearchParams(location.search).get('chatgpt');
    if (!outcome) return;
    history.replaceState(history.state, '', '/settings#ai');
    if (outcome === 'failed' && !connection) {
      provider.value = 'chatgpt';
      describe();
      status.textContent = t('ChatGPT sign-in failed or was cancelled. Check plan access and try again.');
    } else if (outcome === 'welcome' && connection?.chatgpt) {
      const dialog = el('dialog', { class: 'panel deletion-dialog', 'aria-label': 'ChatGPT' },
        el('p', {}, t(planHelp), ' ', usageLink()),
        el('button', { type: 'button', onclick: () => dialog.close() }, t('Got it')));
      section.append(dialog);
      dialog.showModal();
    }
  });
  if (location.hash === '#ai') requestAnimationFrame(() => section.scrollIntoView());
  return section;
}

export function crawlReview(sync) {
  const summary = el('span');
  const panel = el('details', { class: 'run-disclosure' }, el('summary', {}, t('Review matching pages with AI')));
  const ready = el('p', { role: 'status' });
  const enable = el('input', { type: 'checkbox' });
  const path = el('input', { value: '/', maxlength: 256, dir: 'ltr' });
  const questions = el('textarea', { rows: 3, maxlength: 1024, dir: 'auto' }, t(presets[0][1]));
  const number = (value, max) => el('input', { type: 'number', value, min: 1, max, required: true });
  const requests = number(20, 100);
  const tokens = number(100000, 1000000);
  const cents = number(50, 10000);
  const spending = label('Maximum cost (US cents)', cents);
  const approve = el('input', { type: 'checkbox' });
  const permission = el('span');
  const limits = el('div', { class: 'run-crawl-fields' }, label('Request limit', requests), label('Token budget', tokens), spending);
  const fields = el('div', { class: 'stack', hidden: true },
    label('URL path starts with', path), label('Questions (one per line, up to four)', questions), limits,
    el('small', { class: 'run-hint' }, t('One request per unique sample as new pages arrive. Limits are estimates. Cancel from Activity or the report. Review results last until disconnect, restart or the next review.')),
    el('label', {}, approve, ' ', permission));
  const refresh = el('button', { type: 'button', class: 'button lib-small-button' }, t('Refresh connection'));
  let connection;
  async function load() {
    approve.checked = false;
    enable.disabled = approve.disabled = refresh.disabled = true;
    sync();
    try {
      connection = await setupRequest('prompt-status');
      const name = connection?.model && providers[connection.provider]?.[0];
      ready.textContent = name ? name + ' · ' + connection.model + (connection.ratePerMillion ? ' · $' + connection.ratePerMillion + ' per million tokens' : '')
        : t('Connect a model in Settings, then refresh.');
      enable.disabled = !name;
      spending.hidden = !connection?.ratePerMillion;
      permission.textContent = t('For this crawl only, allow {provider} to process my questions and up to 4,096 bytes of visible text per matching page. No URL field or HTML.', { provider: name });
    } catch (error) { ready.textContent = error.message; }
    finally {
      if (enable.disabled) { enable.checked = false; fields.hidden = true; }
      approve.checked = approve.disabled = refresh.disabled = false;
      sync();
    }
  }
  refresh.onclick = load;
  panel.ontoggle = () => { if (panel.open && !connection?.model) load(); };
  enable.onchange = () => { fields.hidden = !enable.checked; };
  panel.append(el('div', { class: 'run-disclosure-body stack' }, el('div', { class: 'row' }, ready, setupLink(), refresh),
    el('label', {}, enable, ' ', t('Review text from this crawl')), fields));
  function showSummary() {
    if (panel.hidden || !enable.checked) return false;
    summary.textContent = [isolateLtr(providers[connection.provider][0] + ' · ' + connection.model),
      isolateLtr(path.value), t('{count} requests', { count: requests.value }),
      t('{count} tokens', { count: tokens.value }), !spending.hidden && isolateLtr('$' + (cents.value / 100).toFixed(2)),
      t(approve.checked ? 'Authorized' : 'Approval required')].filter(Boolean).join(' · ');
    return true;
  }
  return { panel, summary, showSummary, invalidate() { approve.checked = false; }, input(url) {
    if (panel.hidden || !enable.checked) return;
    if (enable.disabled || !approve.checked || !path.value.startsWith('/') || !questions.value.trim() ||
        ![requests, tokens, ...(spending.hidden ? [] : [cents])].every(field => field.checkValidity())) {
      panel.open = true;
      throw new Error(t('Check the AI connection, questions, path and limits. Authorize this run or turn off review.'));
    }
    const { provider, model, connectionId, ratePerMillion } = connection;
    approve.checked = false;
    return { connectionId, path: path.value, authorized: true, plan: { audit: url, provider, model,
      questions: questions.value.split('\n').map(q => q.trim()).filter(Boolean),
      requestLimit: requests.valueAsNumber, tokenLimit: tokens.valueAsNumber, ratePerMillion, costCents: spending.hidden ? 0 : cents.valueAsNumber } };
  }, approve };
}

export function crawlReviewResults(audit) {
  const summary = el('summary', {}, 'AI content review');
  const status = el('span', { role: 'status' });
  const cancel = el('button', { class: 'button lib-small-button', type: 'button', hidden: true }, 'Cancel review');
  const output = el('div');
  const panel = el('details', {}, summary, output);
  const host = el('div', { class: 'stack' }, el('div', { class: 'row' }, status, cancel), panel);
  let timer, latest, sequence = 0;
  panel.ontoggle = () => { if (panel.open && latest) output.replaceChildren(showReview(latest)); };
  async function refresh(stop = false) {
    clearTimeout(timer);
    const ticket = ++sequence;
    try {
      const result = await setupRequest('audit-review', { audit, cancel: stop });
      if (ticket !== sequence) return;
      latest = result;
      if (!result) {
        host.replaceChildren(el('small', { class: 'muted' }, 'The AI review is no longer in this session.'));
        return;
      }
      const running = result.state === 'running';
      cancel.hidden = !running;
      status.textContent = 'AI review · ' + result.state + ' · ' + result.results.length + ' results';
      summary.textContent = 'Review details · ' + result.excluded + ' excluded · Duplicates ' + result.duplicates + ' · ' +
        result.failed + ' failed · ' + result.unassessed + ' unassessed · ' + result.budgetExhausted + ' over budget';
      if (panel.open) output.replaceChildren(showReview(result));
      if (running) timer = setTimeout(() => { if (host.isConnected) refresh(); }, 1800);
    } catch (error) {
      if (ticket !== sequence) return;
      status.textContent = error.message;
      cancel.hidden = false;
      timer = setTimeout(() => { if (host.isConnected) refresh(stop); }, 3000);
    }
  }
  cancel.onclick = () => refresh(true);
  refresh();
  return host;
}

export function promptReview(endpoint, selection) {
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
  const range = el('span', { dir: 'ltr' });
  const pagination = el('div', { class: 'row', hidden: true }, previous, range, next);
  const samples = el('div', { class: 'prompt-samples' });
  const count = el('strong', { 'aria-live': 'polite' });
  const clear = el('button', { type: 'button', class: 'inline-action' }, t('Clear selection'));
  const limitHint = el('span', { class: 'muted', 'aria-live': 'polite' });
  const questions = presets.map(([, question]) => el('textarea', { rows: 2, maxlength: 256, dir: 'auto' }, t(question)));
  const provider = providerSelect(true);
  const model = el('input', { required: true, dir: 'ltr', maxlength: 100, placeholder: 'llama3.2' });
  const maxPages = 10;
  const requests = number(3, maxPages);
  const tokens = number(25000, 100000);
  const rate = priceInput();
  const cents = number(25, 10000);
  const consent = el('input', { type: 'checkbox', required: true });
  const permission = el('span');
  const price = label('USD per million tokens', rate);
  const priceHint = el('p', { class: 'muted' }, t('Enter the higher input or output price, rounded up. This is a spending estimate, not a billing guarantee.'));
  const budgets = fields(price, label('Maximum cost (US cents)', cents));
  const usage = el('p', {}, t(planHelp), ' ', usageLink());
  const external = el('fieldset', { class: 'stack', hidden: true, disabled: true },
    el('legend', {}, t('External processing')),
    priceHint, budgets, usage,
    el('label', {}, consent, ' ', permission));
  const setup = el('p', { class: 'muted' });
  const start = el('button', { type: 'submit', class: 'button primary', disabled: true }, t('Review selected pages'));
  const cancel = el('button', { type: 'button', hidden: true }, t('Cancel'));
  const status = el('p', { role: 'status' });
  const output = el('div');
  const current = el('strong');
  const refresh = el('button', { type: 'button', class: 'inline-action' }, t('Refresh connection'));
  const manage = setupLink();
  const manual = el('details', {}, el('summary', {}, t('Manual model setup')),
    fields(label('Provider', provider), label('Model', model)), setup);
  const controls = el('fieldset', { class: 'stack', hidden: true, disabled: true },
    el('div', { class: 'row' }, current, manage, refresh), manual,
    fields(label('Input source', source), extraction, load),
    el('div', { class: 'row' }, count, clear, limitHint),
    samples, pagination,
    el('details', {}, el('summary', {}, t('Questions · preset v1')),
      el('p', { class: 'muted' }, t('Edit any question or clear it to skip it. The model receives only these questions and each selected sample.')),
      el('div', { class: 'prompt-questions' }, questions.map((q, i) => label(presets[i][0], q)))),
    el('details', {}, el('summary', {}, t('Request and token limits')),
      fields(label('Request limit', requests), label('Token budget', tokens))),
    external, el('div', { class: 'row' }, start));
  const setupAction = setupLink();
  const form = el('form', { class: 'stack prompt-review' },
    el('p', {}, t('Select pages and ask the same questions about each one. Check the quotes against the saved text. Scores stay unchanged. Download results before leaving.')),
    el('div', { class: 'row' }, el('label', {}, enable, ' ', t('Enable AI review for this report')), setupAction),
    controls, status, cancel, output);

  let connection;
  async function connect() {
    const task = active = new AbortController();
    controls.disabled = true;
    consent.checked = false;
    status.textContent = t('Loading…');
    let session, failure;
    try {
      session = await setupRequest('prompt-status');
    } catch (error) {
      failure = error.message;
    }
    if (active !== task) return;
    active = null;
    controls.disabled = false;
    connection = session?.model ? session : null;
    manual.hidden = Boolean(connection);
    manage.textContent = connection ? t('Settings') : t('Set up AI');
    manual.open = false;
    provider.value = connection?.provider ?? 'ollama';
    model.value = connection?.model ?? '';
    rate.value = connection?.ratePerMillion || '';
    price.hidden = priceHint.hidden = rate.readOnly = Boolean(connection);
    status.textContent = failure ?? '';
    settings();
    if (connection && enable.checked && !samples.childElementCount) preview(0);
  }
  refresh.onclick = connect;

  let active, offset = 0;
  const selected = new Map();
  function clearSelection() {
    selected.clear();
    consent.checked = false;
    for (const check of samples.querySelectorAll('input')) check.checked = false;
    settings();
  }
  clear.onclick = clearSelection;
  function reset() {
    active?.abort();
    active = null;
    samples.replaceChildren();
    clearSelection();
    if (!enable.checked) output.replaceChildren();
    pagination.hidden = start.disabled = cancel.hidden = true;
    controls.disabled = controls.hidden = !enable.checked;
    status.textContent = '';
  }
  enable.onchange = () => {
    reset();
    setupAction.hidden = enable.checked;
    if (enable.checked) connect();
  };
  source.onchange = () => { extraction.hidden = source.value !== 'extract'; reset(); };
  name.oninput = reset;
  function settings() {
    const plan = provider.value === 'chatgpt';
    const local = !plan && !providers[provider.value][2];
    usage.hidden = !plan;
    budgets.hidden = cents.disabled = rate.disabled = plan || local;
    const destination = connection?.chatgpt ? accountName(connection.chatgpt.index) : providers[provider.value][0];
    current.textContent = model.value.trim() ? destination + ' / ' + model.value.trim()
      : t('Choose a model in Settings, then refresh the connection here.');
    external.disabled = external.hidden = local;
    model.maxLength = provider.value === 'lmstudio' ? 256 : 100;
    model.placeholder = provider.value === 'ollama' ? 'llama3.2' : '';
    if (provider.value === 'lmstudio') setup.textContent = t(lmHelp);
    else if (local) setup.replaceChildren(t('Use an installed local model. Ollama must be running on port 11434 with cloud features disabled.'));
    else setup.replaceChildren(t('Before starting Sonjoo, set'), ' ', el('code', {}, 'SONJOO_' + provider.value.toUpperCase() + '_API_KEY'));
    permission.textContent = t('I authorize sending the selected samples and questions to') + ' ' +
      (plan ? destination : provider.selectedOptions[0].textContent) + ' / ' + model.value.trim() + ' (' + selected.size + ').';
    count.textContent = t('Selected pages: {count}', { count: selected.size });
    clear.disabled = !selected.size;
    const overLimit = selected.size > requests.valueAsNumber;
    limitHint.textContent = overLimit ? t('Request limit: {limit}. Change it under “{settings}”.', {
      limit: requests.value, settings: t('Request and token limits'),
    }) : selected.size === maxPages ? t('Maximum 10 pages per review.') : '';
    consent.disabled = Boolean(active) || !selected.size || overLimit || !model.value.trim();
    start.disabled = consent.disabled || (!local && !consent.checked);
  }
  controls.oninput = event => {
    if (event.target !== consent) consent.checked = false;
    settings();
  };
  settings();
  async function preview(page) {
    if (!extraction.hidden && !name.value.trim()) {
      status.textContent = t('Enter an extraction name.'); name.focus(); return;
    }
    active?.abort();
    const task = active = new AbortController();
    consent.checked = false;
    settings();
    const query = new URLSearchParams(selection());
    query.set('promptSource', extraction.hidden ? 'body' : 'extract:' + name.value.trim());
    query.set('limit', 10);
    query.set('offset', page);
    status.textContent = t('Loading…');
    try {
      const data = await api(endpoint + '?' + query, { signal: task.signal });
      if (active !== task) return;
      samples.replaceChildren();
      offset = page;
      status.textContent = data.rows.length ? '' : t('No matching pages');
      if (data.rows.length && !data.rows.some(row => row.text.trim())) {
        status.append(t('No samples available. Save text for content analysis or configure a matching extraction before crawling.'),
          ' ', el('a', { href: '/run?mode=crawl' }, t('New audit')));
      }
      pagination.hidden = data.total <= 10;
      range.textContent = (offset + 1) + '–' + (offset + data.rows.length) + ' / ' + data.total;
      previous.disabled = !offset;
      next.disabled = offset + 10 >= data.total;
      for (const row of data.rows) {
        const saved = selected.get(row.url);
        if (saved && saved.text !== row.text) selected.delete(row.url);
        const check = el('input', { type: 'checkbox', disabled: !row.text.trim(), checked: selected.has(row.url) });
        check.onchange = () => {
          if (!check.checked) selected.delete(row.url);
          else if (selected.size < maxPages) selected.set(row.url, row);
          else check.checked = false;
          consent.checked = false;
          settings();
        };
        samples.append(el('div', {}, el('label', {}, check, ' ', el('bdi', { dir: 'ltr' }, row.url)),
          row.text.trim() ? el('details', {}, el('summary', {}, t('Inspect sample'), row.limited && t(' · Truncated sample')),
            el('p', { dir: 'auto' }, row.text)) : el('small', {}, t('No captured value'))));
      }
    } catch (error) {
      if (active === task) status.textContent = error.message;
    } finally {
      if (active === task) {
        active = null;
        settings();
      }
    }
  }
  load.onclick = () => preview(0);
  previous.onclick = () => preview(offset - 10);
  next.onclick = () => preview(offset + 10);
  cancel.onclick = () => active?.abort();
  form.onsubmit = async event => {
    event.preventDefault();
    if (active || !enable.checked || start.disabled) return;
    const plan = {
      audit: endpoint, provider: provider.value, model: model.value.trim(),
      questions: questions.map(q => q.value.trim()).filter(Boolean),
      requestLimit: requests.valueAsNumber, tokenLimit: tokens.valueAsNumber,
      ratePerMillion: budgets.hidden ? 0 : rate.valueAsNumber, costCents: budgets.hidden ? 0 : cents.valueAsNumber,
    };
    const task = active = new AbortController();
    const body = JSON.stringify({ action: 'prompt', connectionId: connection?.connectionId, enabled: true, plan, pages: [...selected.values()],
      consent: !external.hidden && consent.checked ? plan.provider + '/' + plan.model : null });
    controls.disabled = true;
    cancel.hidden = false;
    status.textContent = t('Reviewing selected pages…');
    try {
      const data = await api('/api/measurements', { method: 'POST', headers: { 'Content-Type': 'application/json' },
        body, signal: task.signal });
      if (active !== task || task.signal.aborted) return;
      output.replaceChildren(showReview(data));
      const unassessed = data.results.some(page => page.observations.some(row => row.state === 'unassessed'));
      status.textContent = data.results.at(-1)?.error ? t('Review stopped. Check the last result.')
        : unassessed ? t('Some answers could not be assessed. Review the results below.') : t('Review complete.');
    } catch (error) {
      if (active === task) status.textContent = error.message;
    } finally {
      if (active === task) {
        if (task.signal.aborted) status.textContent = t('Review cancelled.');
        active = null;
        controls.disabled = consent.checked = false;
        cancel.hidden = true;
        settings();
      }
    }
  };
  function reorder() {
    if (!controls.disabled && (active || samples.childElementCount)) preview(0);
  }
  return { form, controls, reset, reorder };
}
