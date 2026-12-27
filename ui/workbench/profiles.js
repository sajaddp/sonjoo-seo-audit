import { t } from './locale.js';
import { api, classificationLabels, el, getInfo, icon } from './core.js';
import { extractionProfile } from './extraction-profile.js';

const endpoint = '/api/profiles';
const json = { 'Content-Type': 'application/json' };

export function normalizeWebsiteAddress(value) {
  value = value.trim();
  if (!value || /^[/?#]|[\t\r\n\\]/u.test(value)) return '';
  const explicit = /^[a-z][a-z\d+.-]*:\/\//i.test(value);
  const authority = value.split(/[/?#]/, 1)[0];
  if (!explicit && !authority.includes('.') && !authority.startsWith('[') && !/^localhost(?::\d+)?$/i.test(authority)) return '';
  try {
    const url = new URL(explicit ? value : `https://${value}`);
    return ['http:', 'https:'].includes(url.protocol) && url.hostname && !url.username && !url.password ? url.href : '';
  } catch {
    return '';
  }
}

export function settingsSearch() {
  const search = el('input', { type: 'search', placeholder: t('Find a setting'), 'aria-label': t('Find a setting') });
  const matches = el('div', { class: 'setting-matches', 'aria-live': 'polite' });
  search.addEventListener('input', () => {
    matches.replaceChildren();
    const term = search.value.trim().toLowerCase();
    if (!term) return;
    for (const group of search.form.querySelectorAll('details')) {
      const heading = group.querySelector('summary');
      if (!heading || group.closest('[hidden]')) continue;
      const labels = [...group.querySelectorAll('label')].filter(label => label.closest('details') === group && !label.closest('[hidden]'));
      const match = labels.find(label => label.textContent.toLowerCase().includes(term));
      if (!match && !heading.textContent.toLowerCase().includes(term)) continue;
      const name = heading.textContent.trim();
      matches.append(el('button', { type: 'button', onclick: () => {
        for (let parent = group; parent; parent = parent.parentElement.closest('details')) parent.open = true;
        const target = match?.control;
        const focus = target && !target.disabled && target.getClientRects().length ? target : heading;
        focus.focus();
        focus.scrollIntoView({ block: 'center' });
      } }, name));
    }
    if (!matches.childElementCount) matches.append(t('No matching settings.'));
  });
  search.addEventListener('keydown', event => {
    if (event.key === 'Enter') {
      event.preventDefault();
      matches.querySelector('button')?.click();
    }
  });
  return el('div', { class: 'setting-search' }, icon('search', 17), search, matches);
}

export function profileHref(url) {
  return '/sites?' + new URLSearchParams({ profileSite: url }) + '#crawl-profiles';
}

export async function loadCrawlProfiles(url) {
  const response = await api(endpoint + '?' + new URLSearchParams({ url }));
  return Array.isArray(response) ? response : response.profiles;
}

export const profileLabel = (profile) => profile.isDefault ? `${profile.name} (site default)` : profile.name;
export const profileScope = (options = {}) => options.urlList ? 'list' : options.crawl === true ? 'crawl' : 'single';
export const profileRendering = (options = {}, fallback = false) => options.measureCwv ?? Boolean(options.mobile || options.simulateInteraction || fallback);

const field = (label, input, hint) => el('label', { class: 'field profile-field' },
  el('span', { class: 'label' }, label), input, hint && el('small', { class: 'muted' }, hint));
const action = (text, onClick) => el('button', { type: 'button', class: 'button', onClick }, text);
const checkbox = (label, checked) => {
  const input = el('input', { type: 'checkbox' });
  input.checked = checked;
  return { input, label: el('label', { class: 'run-toggle' }, input, el('strong', {}, label)) };
};
export function mobileBudgetFields(value) {
  const count = el('input', { type: 'number', min: 1, max: 4294967295, step: 1, required: true });
  const all = checkbox(t('All eligible pages'), false);
  const limit = field(t('Mobile attempts'), count);
  const panel = el('div', { class: 'stack' }, all.label, limit);
  function sync(visible) {
    panel.hidden = !visible;
    count.disabled = !visible || all.input.checked;
    limit.hidden = all.input.checked;
  }
  function restore(budget) {
    all.input.checked = budget === 'all';
    count.value = all.input.checked ? 25 : budget ?? 25;
  }
  restore(value);
  all.input.onchange = () => sync(!panel.hidden);
  return { panel, count, all: all.input, sync, restore, value: () => all.input.checked ? 'all' : count.valueAsNumber };
}

const choice = (values, selected) => {
  const input = el('select', {}, values.map(([value, name]) => el('option', { value }, name)));
  input.value = selected;
  return input;
};
const disclose = (label, ...children) => el('details', { class: 'run-disclosure profile-disclosure' },
  el('summary', {}, el('span', {}, label)), el('div', { class: 'run-disclosure-body profile-section' }, ...children));
const lines = (input) => input.value.split(/\r?\n/).map((value) => value.trim()).filter(Boolean);
const lineField = (values = []) => el('textarea', { rows: 2, spellcheck: 'false' }, values.join('\n'));
const grid = (...children) => el('div', { class: 'profile-grid' }, ...children);
const priorityChoices = [['normal', t('Normal')], ['high', 'Higher'], ['low', 'Lower'], ['ignore', 'Hide from fix queue']];

function repairPreferences(overrides = {}, title, change) {
  const priorities = new Map(Object.entries(overrides).filter(([, value]) => value.priority || value.fail_ci || value.classification)
    .map(([id, value]) => [id, value.priority ?? 'normal']));
  const classifications = new Map([...priorities.keys()].map(id => [id, overrides[id].classification ?? 'default']));
  const classification = choice([['default', 'Use recorded result'], ...Object.entries(classificationLabels)], 'default');
  const required = checkbox('Require this rule in CI', false);
  const gates = new Set([...priorities.keys()].filter((id) => overrides[id].fail_ci));
  const rules = new Map();
  const rows = el('ul', { class: 'profile-priorities' });
  const rule = choice([['', 'Choose a rule']], '');
  const priority = choice(priorityChoices, 'normal');
  const status = el('p', { class: 'muted', role: 'status' });
  const add = action('Apply rule settings', () => {
    if (!rule.value) return;
    priorities.set(rule.value, priority.value);
    classifications.set(rule.value, classification.value);
    if (required.input.checked) gates.add(rule.value);
    else gates.delete(rule.value);
    status.textContent = `Settings applied to ${rules.get(rule.value) ?? rule.value}.`;
    render();
    change();
  });
  const details = disclose(title,
    el('p', { class: 'muted' }, 'By default, failures are issues and warnings stay warnings. Classification changes the label only. Hidden repairs remain in All checks.'),
    rows,
    grid(field('Rule to configure', rule), field('Repair priority', priority), field('Report classification', classification)),
    required.label,
    el('small', { class: 'muted' }, 'A required rule must be selected, measured and pass, even when hidden. The security.txt check is evidence only.'),
    el('div', { class: 'row profile-actions' }, add), status);
  const syncEditor = () => {
    add.disabled = !rule.value;
    priority.disabled = classification.disabled = !rule.value;
    classification.value = classifications.get(rule.value) ?? 'default';
    required.input.disabled = !rule.value || rule.value === 'security-security-txt';
    required.input.checked = gates.has(rule.value);
    priority.value = priorities.get(rule.value) ?? 'normal';
  };
  function render() {
    rows.replaceChildren(...[...priorities].sort(([first], [second]) =>
      (rules.get(first) ?? first).localeCompare(rules.get(second) ?? second))
      .map(([id, value]) => {
        const name = rules.get(id) ?? id;
        const edit = el('button', { type: 'button', class: 'button', disabled: !rules.has(id),
          'aria-label': `Edit settings for ${name}`, onClick: () => { rule.value = id; syncEditor(); priority.focus(); } }, t('Edit'));
        return el('li', {}, el('span', {}, name), el('span', { class: 'muted' }, priorityChoices.find(([key]) => key === value)?.[1],
          classificationLabels[classifications.get(id)] && ' · ' + classificationLabels[classifications.get(id)],
          gates.has(id) && ' · Required in CI'), edit);
      }));
    rows.hidden = !priorities.size;
    syncEditor();
  }
  rule.onchange = syncEditor;
  rule.disabled = true;
  details.addEventListener('toggle', async () => {
    if (!details.open || rules.size || details.dataset.loading === 'true') return;
    details.dataset.loading = 'true';
    status.textContent = 'Loading rules…';
    try {
      const catalog = await api('/api/rules');
      for (const { id, name } of catalog.sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id))) {
        rules.set(id, name);
        rule.append(el('option', { value: id }, `${name} (${id})`));
      }
      rule.disabled = !rules.size;
      status.textContent = rules.size ? '' : 'No rules are available.';
      render();
    } catch (error) {
      status.textContent = `${error.message} Close and reopen the section to retry.`;
    } finally {
      delete details.dataset.loading;
    }
  });
  render();
  return {
    details,
    reset() {
      gates.clear();
      classifications.clear();
      for (const id of priorities.keys()) priorities.set(id, 'normal');
      status.textContent = '';
      render();
    },
    changed() {
      const changes = {};
      for (const [id, value] of priorities) {
        const original = overrides[id] ?? {};
        const entry = {};
        const label = classifications.get(id) ?? 'default';
        if (label !== (original.classification ?? 'default')) entry.classification = label;
        if (value !== (original.priority ?? 'normal')) entry.priority = value;
        if (gates.has(id) !== Boolean(original.fail_ci)) entry.fail_ci = gates.has(id);
        if (Object.keys(entry).length) changes[id] = { ...original, ...entry };
      }
      return changes;
    },
  };
}

export function auditConfigurationFields(config = {}, selected = [], { ciDefaults, temporary = false, change = () => {} } = {}) {
  const crawler = config.crawler ?? {};
  const rules = config.rules ?? {};
  const include = lineField(crawler.include);
  const exclude = lineField(crawler.exclude);
  const compare = checkbox('Compare simulated crawler responses', crawler.compare_crawler_responses === true);
  const agents = lineField(crawler.comparison_agents);
  compare.input.onchange = change;
  agents.oninput = change;
  const prefixes = lineField(crawler.missing_route_prefixes);
  prefixes.oninput=change;
  const slash = checkbox('Check alternate trailing slashes (up to 8 extra requests)', crawler.check_slash_variants === true);
  slash.input.onchange = change;
  const linkRules = lineField(crawler.exclude_link_selectors);
  const allow = lineField(crawler.allow_query_params);
  const drop = lineField(crawler.drop_query_prefixes);
  const enable = lineField(rules.enable);
  const disable = lineField(rules.disable);
  const categorySet = new Set(selected);
  const categories = el('details', { class: 'profile-category-menu' }, el('summary', {}, 'Select categories'));
  const categoriesBody = el('div', { class: 'profile-category-list' });
  categories.append(categoriesBody);
  for (const input of [include, exclude, linkRules, allow, drop, enable, disable]) input.oninput = change;
  categories.addEventListener('toggle', async () => {
    if (!categories.open || categories.dataset.loaded === 'true') return;
    categoriesBody.replaceChildren(el('p', { role: 'status' }, 'Loading categories…'));
    try {
      const info = await getInfo();
      const inputs = (info.categories ?? []).map(({ id, name: label }) => {
        const row = checkbox(label, categorySet.has(id));
        row.input.onchange = () => {
          if (row.input.checked) categorySet.add(id);
          else categorySet.delete(id);
          change();
        };
        return row.label;
      });
      categories.dataset.loaded = 'true';
      categoriesBody.replaceChildren(...inputs);
    } catch (error) {
      categoriesBody.replaceChildren(el('p', { role: 'alert' }, error.message), el('p', {}, 'Close and reopen the section to retry.'));
    }
  });
  const title = (label) => temporary ? `${label} for this audit` : label;
  const thresholds = {};
  for (const key of ['fail_under', 'min_coverage']) {
    const input = el('input', { type: 'number', min: 0, max: 100, step: 'any', required: true });
    input.value = config.ci?.[key] ?? ciDefaults?.[key] ?? '';
    input.oninput = change;
    thresholds[key] = input;
  }
  const repairs = repairPreferences(rules.override, title('Repair priorities and classification'), change);
  return {
    setDefaults(ci) {
      ciDefaults = ci;
      for (const [key, input] of Object.entries(thresholds)) {
        if (!input.value) input.value = ci[key];
      }
    },
    sections: [disclose(title('URL filters'),
      el('p', { class: 'muted' }, 'Enter one pattern or parameter name per line.'),
      slash.label,field('Missing-page probes · up to four paths',prefixes,'One prefix per line, such as /products/. Leave empty to disable extra requests. Linked crawls only.'),
      compare.label,
      field('Crawler profiles', agents, 'Leave blank for all or enter one per line. Googlebot, bingbot, OAI-SearchBot, GPTBot, ClaudeBot, PerplexityBot, Applebot.'),
      grid(field('Include URL patterns', include, 'For example, /products/**.'),
        field('Exclude URL patterns', exclude, 'For example, /account/**.'),
        field('Skip links by CSS selector', linkRules, 'Match the link or any ancestor, such as nav or footer. Other links to the same URL, seeds and sitemaps still count.'),
        field('Allowed query parameters', allow), field('Dropped query prefixes', drop))),
    disclose(title('Rule selection'),
      el('p', { class: 'muted' }, 'By default all rules and categories run. Use one pattern per line, with * as a wildcard. Excluding checks can remove security findings and change scoring coverage.'),
      categories, grid(field('Include rule patterns', enable), field('Exclude rule patterns', disable))),
    repairs.details,
    disclose(title('CI policy'),
      el('p', { class: 'muted' }, 'Set required rules under Repair priorities and classification. Thresholds affect CI results only.'),
      grid(field('Minimum score', thresholds.fail_under), field('Minimum coverage (%)', thresholds.min_coverage)),
      action('Restore rule and CI defaults', () => {
        if (!ciDefaults || !confirm('Run all categories and rules, restore default priorities and classifications, and remove required rules and custom CI thresholds?')) return;
        categorySet.clear();
        for (const input of categoriesBody.querySelectorAll('input')) input.checked = false;
        enable.value = '*';
        disable.value = '';
        for (const [key, input] of Object.entries(thresholds)) input.value = ciDefaults[key];
        repairs.reset();
        change();
      }))],
    categories: () => [...categorySet],
    changed() {
      const patch = {};
      if (compare.input.checked !== (crawler.compare_crawler_responses === true)) (patch.crawler ??= {}).compare_crawler_responses = compare.input.checked;
      if (slash.input.checked !== (crawler.check_slash_variants === true)) (patch.crawler ??= {}).check_slash_variants = slash.input.checked;
      for (const [section, fields] of [
        ['crawler', { include, exclude, comparison_agents: agents, missing_route_prefixes: prefixes, exclude_link_selectors: linkRules, allow_query_params: allow, drop_query_prefixes: drop }],
        ['rules', { enable, disable }],
      ]) {
        for (const [key, input] of Object.entries(fields)) {
          const value = lines(input);
          if (JSON.stringify(value) !== JSON.stringify(config[section]?.[key] ?? [])) {
            (patch[section] ??= {})[key] = value;
          }
        }
      }
      for (const [key, input] of Object.entries(thresholds)) {
        if (ciDefaults && input.valueAsNumber !== (config.ci?.[key] ?? ciDefaults[key])) {
          (patch.ci ??= {})[key] = input.valueAsNumber;
        }
      }
      const overrides = repairs.changed();
      if (Object.keys(overrides).length) (patch.rules ??= {}).override = overrides;
      return patch;
    },
  };
}

function profileEditor(site, profile, defaults, onSave, onCancel) {
  const current = profile?.options ?? {};
  const config = profile?.config ?? {};
  const crawler = config.crawler ?? {};
  const rules = config.rules ?? {};
  const name = el('input', { type: 'text', required: true, maxlength: 80, value: profile?.name ?? '' });
  const address = el('input', { type: 'text', inputmode: 'url', required: true, maxlength: 2048, value: profile?.url ?? site });
  const scope = choice([['crawl', t('Website crawl')], ['single', t('Single page')], ['list', t('URL list')]],
    profile ? profileScope(current) : 'crawl');
  const list = el('textarea', { rows: 4, spellcheck: 'false' }, current.urlList ?? '');
  const listLabel = field(t('URLs, one per line'), list, 'Every URL must use the same scheme, host, and port as the profile.');
  const preferred = checkbox('Use as the site default', profile?.isDefault ?? false);
  const rendering = checkbox(t('Render with Chromium'), profileRendering(current, defaults.measureCwv));
  const sitemaps = checkbox(t('Discover URLs from XML sitemaps'), current.discoverSitemaps ?? defaults.discoverSitemaps);
  const mobile = checkbox(t('Mobile parity'), current.mobile === true);
  const budget = mobileBudgetFields(current.mobileBudget);
  const interaction = checkbox(t('Simulate interaction'), current.simulateInteraction === true);
  const staging = checkbox('Staging mode', current.staging === true);
  const save = checkbox('Save audit reports', current.save !== false);
  const external = checkbox('Check external links', config.external_links?.enabled !== false);

  const numeric = (min, max, value = '') => el('input', { type: 'number', min, max, step: 1, inputmode: 'numeric', value });
  const maxPages = numeric(1, Number.MAX_SAFE_INTEGER, current.maxPages ?? defaults.maxPages);
  const maxDepth = numeric(0, 10000, current.maxDepth ?? '');
  const depthField = field(t('Crawl depth limit'), maxDepth,
    '0 collects only starting URLs. Sitemaps can supply more starting URLs. Leave blank to inherit the configured limit.');
  maxDepth.setAttribute('aria-label', t('Crawl depth limit'));
  maxDepth.setAttribute('aria-describedby', 'profile-depth-hint');
  depthField.lastElementChild.id = 'profile-depth-hint';
  const concurrency = numeric(1, 20, current.concurrency ?? 3);
  const timeout = numeric(1000, 120000, current.timeout ?? 30000);
  const duration = numeric(10, 3600, current.maxDuration ?? '');
  const perHost = numeric(1, 5, crawler.per_host_concurrency);
  const pause = numeric(0, 60000, crawler.per_host_delay_ms);
  const agent = el('input', { type: 'text', value: crawler.user_agent ?? '' });
  const ruleFields = auditConfigurationFields(config, current.categories, { ciDefaults: defaults.ci });
  const network = el('input', { type: 'text', value: crawler.network_profile ?? '', maxlength: 48, pattern: '[A-Za-z0-9_\\-]+', autocomplete: 'off' });
  const renderSettings = crawler.rendering ?? {};
  const actions = lineField((renderSettings.interactions ?? []).map(action =>
    action.scroll ? 'scroll ' + action.scroll : 'mouseover ' + action.mouseover));
  const consent = checkbox('I authorize these browser interactions on this site', renderSettings.authorize_interactions === true);
  const original = lineField();
  const unavailable = checkbox('Original policy unavailable', false);
  unavailable.input.onchange = () => {
    original.disabled = unavailable.input.checked;
    if (original.disabled && selectTemplate.value === 'original') selectTemplate.selectedIndex = -1;
    selectTemplate.querySelector('[value="original"]').disabled = original.disabled;
    result.hidden = true;
  };
  const simulated = el('textarea', { rows: 5, spellcheck: 'false' }, crawler.robots_simulation?.text ?? '');
  const override = checkbox('I authorize this local policy for linked crawls of ' + new URL(site).origin,
    crawler.robots_simulation?.authorized === true);
  const testUrl = el('input', { type: 'text', value: address.value, maxlength: 2048 });
  const result = el('pre', { role: 'status', hidden: true });
  const testProfile = el('select', {}, el('option',{value:''},'Use profile user agent'));
  getInfo().then(info=>Object.entries(info.robotsProfiles || {}).forEach(([token,name])=>
    testProfile.append(el('option',{value:token},name+' · '+token)))).catch(()=>{testProfile.disabled=true;});
  const directive = el('select',{},['User-agent','Allow','Disallow','Sitemap','Comment'].map(label=>el('option',{},label)));
  const value = el('input',{placeholder:'* or a path starting with /'});
  const warning = el('p',{role:'status'});
  const copied = el('span',{role:'status'});
  const selectTemplate = el('select',{},[
    ['Start blank',''],['Copy original with comments',null],['Allow all crawlers','User-agent: *\nAllow: /'],
    ['Block all crawlers','User-agent: *\nDisallow: /'],
    ['Restrict a folder for one crawler','User-agent: Googlebot\nDisallow: /private/\nAllow: /private/help/']
  ].map(([label,policy])=>el('option',{value:policy??'original'},label)));
  function refreshPolicy() {
    copied.textContent = "";
    result.hidden=true;
    const blocks = /^\s*disallow:\s*\/(?:\*)?\s*(?:#.*)?$/im.test(simulated.value);
    const lines = simulated.value.split(/\r?\n/).map(line=>line.split('#')[0].trim());
    const allowed = new Set(lines.filter(line=>/^allow:/i.test(line)).map(line=>line.slice(6).trim()));
    const conflicts=lines.some(line=>/^disallow:/i.test(line)&&allowed.has(line.slice(9).trim()));
    warning.textContent = [blocks && 'Review broad blocks before export.', conflicts && 'Allow and Disallow use the same path. Check group scope.'].filter(Boolean).join(' ');
  }
  function changePolicy(text) {
    simulated.value=text;
    simulated.dispatchEvent(new Event('input',{bubbles:true}));
  }
  simulated.addEventListener('input',refreshPolicy);
  testProfile.onchange=()=>{result.hidden=true;};
  refreshPolicy();
  const builder=el('div',{class:'stack'},field('Start from',selectTemplate),
    action('Apply template',()=>{
      if (selectTemplate.selectedIndex < 0 || (selectTemplate.value === 'original' && original.disabled)) {
        warning.textContent = 'Choose an available template.';
        return;
      }
      if (!simulated.value || confirm('Replace the proposal, including its comments and custom directives?'))
        changePolicy(selectTemplate.value==='original'?original.value:selectTemplate.value);
    }),field('Directive',directive),field('Value',value),action('Append line',()=>{
      const next=value.value.trim();
      if (directive.value==='Sitemap' && (!/^https?:\/\/[^\s/]/i.test(next) || !URL.canParse(next) || /\s/.test(next))) {warning.textContent='Enter an absolute sitemap URL.';return;}
      changePolicy(simulated.value+(simulated.value&&!simulated.value.endsWith('\n')?'\n':'')+(directive.value==='Comment'?'# ':directive.value+': ')+next+'\n');
    }));
  const files=el('div',{class:'row'},action('Copy robots.txt',async()=>{
    try {await navigator.clipboard.writeText(simulated.value); copied.textContent=t('Copied');}
    catch {simulated.select();copied.textContent='Clipboard unavailable. Copy the selected text manually.';}
  }),action('Download robots.txt',()=>{
    const link=el('a',{download:'robots.txt',href:URL.createObjectURL(new Blob([simulated.value],{type:'text/plain'}))});
    link.click(); setTimeout(()=>URL.revokeObjectURL(link.href),1000);
  }), copied);
  const compare = action('Compare local policies', async () => {
    compare.disabled = true;
    result.hidden = false;
    try {
      const evidence = await api('/api/robots/compare', { method: 'POST', headers: json,
        body: JSON.stringify({ url: testUrl.value.trim(), original: unavailable.input.checked ? null : original.value, simulated: simulated.value,
          agent: testProfile.value || agent.value.trim() || undefined }) });
      const decision = row => row.state === 'unavailable' ? t('Unavailable') : [row.state, 'group ' + (row.matchedGroup ?? 'none'),
        row.directive ? row.directive.name + ' ' + row.directive.value + ' (line ' + row.directive.line + ')' : 'no matching directive'].join(' · ');
      result.textContent = ['Original · ' + decision(evidence.original), 'Simulated · ' + decision(evidence.simulated)].join('\n');
    } catch (error) {
      result.textContent = error.message;
    } finally { compare.disabled = false; }
  });
  for (const control of [original, simulated, testUrl, agent]) control.addEventListener('input', () => { result.hidden = true; });
  const extraction = extractionProfile(site, config.custom?.extract, () => network.value.trim());
  const status = el('p', { class: 'profile-error', role: 'alert', tabindex: '-1' });
  const submit = el('button', { type: 'submit', class: 'button primary' }, 'Save profile');
  const title = el('h3', { tabindex: '-1' }, profile ? 'Edit crawl profile' : 'New crawl profile');
  const form = el('form', { class: 'profile-editor' },
    el('header', {}, title, el('p', { class: 'muted' },
      'Changes apply to future audits and schedules using this profile. Saved reports stay unchanged.')),
    grid(field('Profile name', name), field('Starting URL', address), field('Crawl scope', scope),
      field(t('Page limit'), maxPages)), listLabel,
    el('div', { class: 'profile-toggles' }, preferred.label, rendering.label, sitemaps.label, mobile.label, interaction.label), budget.panel,
    el('div', { class: 'profile-find' }, el('h4', {}, 'Crawl configuration'), settingsSearch()),
    disclose('Fetch and network settings',
      grid(field(t('Concurrent requests'), concurrency), field(t('Request timeout (milliseconds)'), timeout),
        field(t('Crawl time limit (seconds)'), duration), depthField, field('Concurrent requests per host', perHost),
        field('Wait between requests to a host (milliseconds)', pause), field('User agent', agent), field('Local network profile', network, 'Name only. Configure the authorized origin, headers and optional SOCKS5 route in SONJOO_NETWORK_PROFILE on this machine.')),
      el('div', { class: 'profile-toggles' }, save.label, staging.label, external.label)),
    disclose('Browser interactions', field('Actions in order', actions,
      'One action per line, up to five. Examples include scroll 600 and mouseover #product. Network requests are blocked once actions start. Standard lab metrics are unavailable.'), consent.label),
    disclose('Local robots.txt simulation',
      field('Original policy for comparison', original, 'Paste a local copy. The comparison does not contact the site.'),
      unavailable.label, builder, field('Simulated policy', simulated, 'An empty policy permits all paths. Only an authorized simulation is saved. The live file is never edited.'),
      warning, files, field('Test crawler',testProfile), field('URL to test', testUrl), compare, result, override.label),
    ...ruleFields.sections, extraction.element,
    el('div', { class: 'row profile-actions' }, submit, action(t('Cancel'), onCancel), status));
  form.addEventListener('invalid', event => {
    for (let section = event.target.closest('details'); section; section = section.parentElement.closest('details')) {
      section.open = true;
    }
  }, true);

  function sync() {
    const linked = scope.value === 'crawl';
    maxPages.disabled = !linked;
    maxDepth.disabled = depthField.hidden = !linked;
    listLabel.hidden = scope.value !== 'list';
    list.disabled = listLabel.hidden;
    list.required = !listLabel.hidden;
    for (const { input, label } of [sitemaps, mobile, interaction]) {
      const visible = input === sitemaps.input ? linked : rendering.input.checked && (input === mobile.input || scope.value === 'single');
      input.disabled = !visible;
      label.hidden = !visible;
    }
    budget.sync(scope.value !== 'single' && !mobile.input.disabled && mobile.input.checked);
  }
  mobile.input.onchange = sync;
  scope.onchange = sync;
  rendering.input.onchange = sync;
  sync();

  form.onsubmit = async (event) => {
    event.preventDefault();
    if (submit.disabled) return;
    status.textContent = '';
    const url = normalizeWebsiteAddress(address.value);
    if (!url || new URL(url).origin !== new URL(site).origin) {
      status.textContent = 'Use a starting URL with the same scheme, host, and port as the profile’s site.';
      address.focus();
      return;
    }
    if (!name.value.trim()) {
      status.textContent = 'Enter a profile name.';
      name.focus();
      return;
    }
    const linked = scope.value === 'crawl';
    const nextOptions = { ...current, crawl: scope.value !== 'single', measureCwv: rendering.input.checked,
      discoverSitemaps: linked && sitemaps.input.checked, mobile: !mobile.input.disabled && mobile.input.checked,
      simulateInteraction: !interaction.input.disabled && interaction.input.checked, staging: staging.input.checked,
      save: save.input.checked, categories: ruleFields.categories() };
    if (!budget.panel.hidden) nextOptions.mobileBudget = budget.value();
    else delete nextOptions.mobileBudget;
    if (scope.value === 'list') nextOptions.urlList = list.value;
    else delete nextOptions.urlList;
    for (const [key, input] of [['maxPages', maxPages], ['concurrency', concurrency], ['timeout', timeout], ['maxDuration', duration]]) {
      if (input.value) nextOptions[key] = input.valueAsNumber;
      else delete nextOptions[key];
    }
    if (linked && maxDepth.value !== '') nextOptions.maxDepth = maxDepth.valueAsNumber;
    else if (linked && current.maxDepth === null) nextOptions.maxDepth = null;
    else delete nextOptions.maxDepth;
    const overrides = ruleFields.changed();
    const nextCrawler = { ...crawler, ...overrides.crawler };
    const nextRules = { ...rules, ...overrides.rules };
    if (overrides.rules?.override) nextRules.override = { ...rules.override, ...overrides.rules.override };
    for (const [key, input] of [['per_host_concurrency', perHost], ['per_host_delay_ms', pause]]) {
      if (input.value) nextCrawler[key] = input.valueAsNumber;
      else delete nextCrawler[key];
    }
    if (agent.value.trim()) nextCrawler.user_agent = agent.value.trim();
    else delete nextCrawler.user_agent;
    if (network.value.trim()) nextCrawler.network_profile = network.value.trim();
    else delete nextCrawler.network_profile;
    const steps = lines(actions);
    if (steps.length || renderSettings.interactions) {
      const parsed = steps.map(step => {
        if (/^scroll [0-9]+$/.test(step)) return { scroll: Number(step.slice(7)) };
        if (step.startsWith('mouseover ')) return { mouseover: step.slice(10).trim() };
        return null;
      });
      if (steps.length && (!consent.input.checked || !rendering.input.checked || parsed.includes(null))) {
        status.textContent = 'Enable Chromium, enter scroll or mouseover actions and authorize them.';
        status.focus();
        return;
      }
      nextCrawler.rendering = { ...renderSettings, interactions: parsed, authorize_interactions: steps.length > 0 };
    }
    if (override.input.checked) {
      if (!linked || staging.input.checked) {
        status.textContent = 'Local policy simulation requires a website crawl with staging mode off.';
        status.focus();
        return;
      }
      nextCrawler.robots_simulation = { origin: new URL(site).origin, text: simulated.value, authorized: true };
    } else delete nextCrawler.robots_simulation;
    const extractionRules = extraction.rules();
    const nextConfig = { ...config, crawler: nextCrawler, rules: nextRules,
      external_links: { ...config.external_links, enabled: external.input.checked } };
    if (overrides.ci) nextConfig.ci = { ...config.ci, ...overrides.ci };
    if (extractionRules.length || Array.isArray(config.custom?.extract)) {
      nextConfig.custom = { ...config.custom, extract: extractionRules };
    }
    submit.disabled = true;
    submit.textContent = 'Saving…';
    try {
      const saved = await api(profile ? `${endpoint}/${encodeURIComponent(profile.id)}` : endpoint, {
        method: profile ? 'PATCH' : 'POST',
        headers: json,
        body: JSON.stringify({ url, name: name.value.trim(), isDefault: preferred.input.checked, options: nextOptions,
          config: nextConfig }),
      });
      await onSave(saved?.profile ?? saved);
    } catch (error) {
      status.textContent = error.message;
      status.focus();
    } finally {
      submit.disabled = false;
      submit.textContent = 'Save profile';
    }
  };
  return form;
}

export function renderCrawlProfiles(initialUrl, onSite) {
  const heading = el('h2', { id: 'crawl-profiles-title' }, t('Crawl profiles'));
  const input = el('input', { type: 'text', inputmode: 'url', autocomplete: 'url', spellcheck: 'false', required: true,
    maxlength: 2048, placeholder: 'https://example.com', value: initialUrl });
  const open = el('button', { type: 'submit', class: 'button' }, 'Show profiles');
  const picker = el('form', { class: 'profile-site-picker' }, field('Website for profiles', input), open);
  const status = el('p', { class: 'profile-status muted', role: 'status' });
  const error = el('p', { class: 'profile-status profile-error', role: 'alert' });
  const content = el('div', { class: 'profile-content' });
  const panel = el('section', { class: 'profile-panel', id: 'crawl-profiles', 'aria-labelledby': heading.id },
    heading, picker, status, error, content);
  let serial = 0;
  let site;
  let profiles = [];
  let defaults;

  function display(focus = false) {
    const create = action('New crawl profile', () => edit());
    create.classList.add('primary');
    const label = el('h3', { tabindex: '-1' }, new URL(site).origin);
    const rows = profiles.map((profile) => {
      const scope = { list: t('URL list'), single: t('Single page'), crawl: t('Website crawl') }[profileScope(profile.options)];
      const count = profile.config?.custom?.extract?.length ?? 0;
      const collection = profileRendering(profile.options, defaults.measureCwv) ? 'Chromium' : t('HTTP responses');
      const editButton = action(t('Edit'), () => edit(profile));
      editButton.setAttribute('aria-label', `Edit ${profile.name}`);
      const use = el('a', { class: 'button', href: '/run?' + new URLSearchParams({ url: profile.url, profileId: profile.id }),
        'aria-label': `Use profile ${profile.name} for a new audit` }, 'Use profile');
      return el('li', { class: 'profile-list-row' }, el('div', {}, el('strong', {}, el('bdi', {}, profile.name)),
        profile.isDefault && el('span', { class: 'pill ok profile-default' }, 'Site default'),
        el('p', { class: 'muted' }, el('bdi', {}, profile.url))),
      el('div', {}, scope, el('p', { class: 'muted' }, [collection, count && `${count} extraction ${count === 1 ? 'rule' : 'rules'}`]
        .filter(Boolean).join(' · '))),
      el('div', { class: 'row profile-actions' }, editButton, use));
    });
    content.replaceChildren(el('div', { class: 'profile-list-head' }, label, create),
      rows.length ? el('ul', { class: 'profile-list' }, ...rows) : el('p', { class: 'muted' }, 'No crawl profiles saved for this site.'));
    if (focus) label.focus();
  }

  function edit(profile) {
    const cancel = () => display(true);
    const form = profileEditor(site, profile, defaults, async () => {
      status.textContent = 'Crawl profile saved.';
      await load(site, true, true);
    }, cancel);
    content.replaceChildren(form);
    form.querySelector('h3').focus();
  }

  async function load(value, focus = false, keepStatus = false) {
    const selected = normalizeWebsiteAddress(value);
    if (!selected) {
      error.textContent = 'Enter an HTTP or HTTPS website URL.';
      input.focus();
      return;
    }
    const token = ++serial;
    open.disabled = true;
    error.textContent = '';
    if (!keepStatus) status.textContent = 'Loading crawl profiles…';
    content.setAttribute('aria-busy', 'true');
    try {
      defaults ??= (await getInfo()).auditDefaults;
      const records = await loadCrawlProfiles(selected);
      if (token !== serial) return;
      site = selected;
      onSite(site);
      profiles = records;
      if (!keepStatus) status.textContent = '';
      display(focus);
    } catch (failure) {
      if (token !== serial) return;
      status.textContent = '';
      error.textContent = failure.message;
    } finally {
      if (token === serial) {
        open.disabled = false;
        content.removeAttribute('aria-busy');
      }
    }
  }

  picker.onsubmit = (event) => {
    event.preventDefault();
    load(input.value, true);
  };
  if (initialUrl) load(initialUrl, location.hash === '#crawl-profiles');
  return panel;
}
