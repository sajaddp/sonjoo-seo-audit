import { crawlReview, crawlReviewResults } from './prompts.js';
import { t } from './locale.js';
import { searchConsoleOptions } from './search-console.js';
import { api, collectionDetails, el, emptyState, formatDate, getInfo, icon, siteMark, pageHeader, reportHref, safeAddress, startAudit, table } from './core.js';
import { announceRun, subscribeRun } from './live.js';
import { mobileBudgetFields, settingsSearch, auditConfigurationFields, loadCrawlProfiles, normalizeWebsiteAddress, profileHref, profileLabel, profileRendering, profileScope } from './profiles.js';

const MAX_BODY_BYTES = 2 * 1024 * 1024;
const RETENTION_MS = 15 * 60 * 1000;
const runIdPattern = /^\d{4}-\d{2}-\d{2}-[a-z0-9]{1,12}$/;
const listSourcePattern = /^\/api\/(audits|runs)\/\d{4}-\d{2}-\d{2}-[a-z0-9]{1,12}$/;
const modes = [
  ['single', t('Single page'), t('Quick check of one URL.')],
  ['crawl', t('Website crawl'), t('Follow links up to your page limit.')],
  ['sitemap', t('XML sitemap'), t('Audit only listed pages.')],
  ['list', t('URL list'), t('Paste URLs or import CSV.')],
];

function activityHref(id, openReport = false) {
  if (!id) return '/activity';
  const query = new URLSearchParams({ run: id });
  if (openReport) query.set('open', 'report');
  return `/activity?${query}`;
}

function completedReportHref(run) {
  return reportHref(run.auditId ?? run.runId, !run.auditId) + (run.source === 'validation' ? '#fix-validation' : '');
}

function rememberCompletedReport(run, path) {
  if (run.source === 'schedule' || run.source === 'validation') return;
  try { sessionStorage.setItem('sonjoo-completed-report', path.split('#')[0]); } catch { /* Optional display state. */ }
}

function setupHref(id) {
  return id ? `/run?${new URLSearchParams({ resumeRun: id })}` : '/run';
}

function buttonLink(text, href, primary = false) {
  return el('a', { class: primary ? 'button primary' : 'button', href }, text);
}

function labelInput(label, input, hint) {
  const text = el('span', { class: 'label' }, label);
  input.setAttribute('aria-label', label);
  if (hint) input.setAttribute('aria-describedby', `${input.id}-hint`);
  return el('label', { class: 'field run-field' }, text, input,
    hint ? el('span', { class: 'run-hint', id: `${input.id}-hint` }, hint) : null);
}

function toggle(label, id, note) {
  const input = el('input', { id, type: 'checkbox', 'aria-label': label, 'aria-describedby': note ? `${id}-hint` : null });
  return {
    input,
    label: el('label', { class: 'run-toggle' }, input,
      el('span', {}, el('strong', {}, label), note ? el('small', { id: `${id}-hint` }, note) : null)),
  };
}

function rangeInput(id, min, max, initial = '') {
  const input = el('input', { id, type: 'number', min, max, step: 1, inputmode: 'numeric' });
  input.value = initial;
  return input;
}

function disclosure(title, content) {
  const detail = el('details', { class: 'run-disclosure' },
    el('summary', {}, el('span', {}, title)),
    el('div', { class: 'run-disclosure-body' }, content));
  return detail;
}

function term(label, value) {
  return el('div', {}, el('dt', {}, label), el('dd', {}, value));
}

function statusMessage(className, role) {
  const element = el('div', { class: className, role, tabindex: '-1' });
  element.hidden = true;
  return element;
}

function setMessage(element, message, extra) {
  element.hidden = !message;
  element.replaceChildren();
  if (message) element.append(el('p', {}, message));
  if (extra) element.append(extra);
}

export function renderSetup(main, { url, welcome = false }) {
  const query = url.searchParams;
  const replayId = query.get('resumeRun');
  const listSource = query.get('fromList');
  const sourceAuditId = query.get('fromAudit');
  const restoreAudit = runIdPattern.test(sourceAuditId ?? '');
  const restoreRun = runIdPattern.test(replayId ?? '');
  const restoreList = listSourcePattern.test(listSource ?? '');
  const requestedMode = query.get('mode');
  const requestedProfile = query.get('profileId');
  let mode = restoreList ? 'list' : modes.some(([id]) => id === requestedMode) ? requestedMode
    : query.get('crawl') === 'false' ? 'single' : 'crawl';
  let capabilities;
  let defaults;
  let wantsChromium = query.get('render') === 'true';
  let findingInfo = true;
  let restoring = restoreList || restoreRun || restoreAudit;
  let activeRun = null;
  let starting = false;
  let invalidInput;
  let selectedProfile;
  let frozenProfile;
  let profileRows = [];
  let profileOrigin;
  let profileTimer;
  let profileSerial = 0;
  let profileLoading = false;
  let profileFailed = false;
  const manual = new Set();

  const targetUrl = el('input', { id: 'audit-address', type: 'text', inputmode: 'url', autocomplete: 'url',
    autocapitalize: 'none', spellcheck: 'false', placeholder: 'example.com', maxlength: 2048 });
  targetUrl.value = query.get('url') ?? '';
  if (restoreList || (restoreRun && !targetUrl.value)) targetUrl.placeholder = 'https://example.com';
  const targetField = labelInput(t('Website URL'), targetUrl, t('A domain or a full page URL.'));
  const profileSelect = el('select', { id: 'audit-profile' }, el('option', { value: '' }, t('Application defaults')));
  const profileLink = el('a', { hidden: true }, t('Manage profiles for this site'));
  const profileStatus = el('p', { class: 'run-hint profile-status', role: 'status' });
  const profileControls = el('div', { class: 'run-profile-controls', hidden: true },
    labelInput(t('Crawl profile'), profileSelect), profileLink,
    el('p', { class: 'run-hint' }, t('Changes to these settings apply only to this audit.')), profileStatus);
  const textarea = el('textarea', { id: 'audit-urls', rows: 5, spellcheck: 'false',
    placeholder: 'https://example.com/about\nhttps://example.com/pricing' });
  const file = el('input', { id: 'audit-csv', type: 'file', accept: '.csv,text/csv' });
  const removeFile = el('button', { type: 'button', class: 'button run-clear-file' }, t('Remove CSV'));
  const inputList = labelInput(t('URLs, one per line'), textarea, t('Use full HTTP or HTTPS addresses. The result records invalid rows.'));
  const listFields = el('div', { class: 'run-list-fields' }, inputList,
    el('div', { class: 'run-file-row' }, labelInput(t('Upload CSV'), file, t('A column named URL can be used alongside other columns.')), removeFile));
  const maxPages = rangeInput('audit-page-limit', 1, Number.MAX_SAFE_INTEGER);
  const step = (direction, label, sign) => el('button', { type: 'button', class: 'button',
    'aria-label': label, onClick: (event) => {
      if (event.currentTarget.getAttribute('aria-disabled') === 'true') return;
      maxPages.stepUp(direction);
      manual.add('maxPages');
      sync();
    } }, sign);
  const decrease = step(-1, t('Decrease page limit'), '−');
  const increase = step(1, t('Increase page limit'), '+');
  maxPages.setAttribute('aria-describedby', 'audit-page-limit-hint');
  const limitField = el('div', { class: 'field run-field' },
    el('label', { for: maxPages.id, class: 'label' }, t('Page limit')),
    el('div', { class: 'run-limit-control' }, decrease, maxPages, increase),
    el('span', { class: 'run-hint', id: 'audit-page-limit-hint' }, t('Maximum pages to collect.')));
  const searchConsole = searchConsoleOptions();
  const targetPanel = el('section', { class: 'run-target', 'aria-labelledby': 'audit-target-title' },
    el('h2', { id: 'audit-target-title' }, t('Audit scope')),
    el('fieldset', { class: 'run-modes' }, el('legend', { class: 'run-sr-only' }, t('Audit mode')),
      ...modes.map(([id, name, description]) => {
        const radio = el('input', { type: 'radio', name: 'audit-mode', value: id,
          'aria-label': name, 'aria-describedby': `audit-mode-${id}-hint` });
        radio.checked = mode === id;
        return el('label', { class: 'run-mode', title: description }, radio, icon(`scope-${id}`, 18), name,
          el('span', { class: 'run-sr-only', id: `audit-mode-${id}-hint` }, description));
      })),
    el('div', { class: 'run-destination' }, targetField, limitField), listFields, profileControls);

  const chromium = toggle(t('Render with Chromium'), 'audit-render', t('Include JavaScript-rendered content and browser measurements.'));
  const chromiumHint = chromium.label.querySelector('small');
  const browserHelp = el('p', { class: 'run-hint', role: 'status' }, t('Checking Chromium availability…'));
  chromium.input.disabled = true;
  chromium.input.checked = wantsChromium;
  const mobile = toggle(t('Mobile parity'), 'audit-mobile', t('Render pages again on mobile. This takes extra time. Failed attempts count toward the limit.'));
  const budget = mobileBudgetFields(query.get('mobileBudget'));
  const interaction = toggle(t('Simulate interaction'), 'audit-interaction', t('Collect interaction measurements for this page.'));
  mobile.input.checked = query.get('mobile') === 'true';
  interaction.input.checked = query.get('simulateInteraction') === 'true';
  const extras = el('div', { class: 'run-browser-options' }, mobile.label, budget.panel, interaction.label);
  const capture = toggle(t('Keep private page evidence'), 'audit-capture',
    t('Only for authorized public URLs. HTML, rendered DOM and screenshots may contain secrets. Stored locally until deleted. Requires a saved crawl.'));
  const warc = toggle(t('Include HTTP responses for WARC export'), 'audit-warc',
    t('Saves same-origin GET responses, redirects and rendered resources within the same budget. Treat archives as sensitive.'));
  warc.label.hidden = true;
  const storage = rangeInput('capture-mib', 1, 256, 32);
  const storageLabel = el('label', { hidden: true }, t('Evidence budget (MiB)'), storage);
  capture.input.onchange = () => { warc.label.hidden = storageLabel.hidden = !capture.input.checked; };
  const recordText = toggle(t('Save text for content analysis'), 'audit-text',
    t('Save text locally for AI review and comparisons. Use only on authorized, non-sensitive pages. Choose optional AI review under Checks and collection.'));
  const ai = el('div', { class: 'run-browser' }, recordText.label,
    el('a', { class: 'run-hint', href: '/settings#ai', target: '_blank', rel: 'noopener' }, t('Set up AI')));
  const sitemaps = toggle(t('Discover URLs from XML sitemaps'), 'audit-discover-sitemaps',
    t('Include eligible URLs listed in the site’s sitemaps.'));
  sitemaps.input.checked = query.get('discoverSitemaps') === 'true';
  const question = el('input', { id: 'audit-question', type: 'text', maxlength: 500, placeholder: t('What is the return policy?') });
  question.value = query.get('question') ?? '';
  const questionSection = disclosure(t('Local answer check'), labelInput(t('Question'), question,
    t('Find supporting text in the entry page using local matching.')));
  questionSection.open = Boolean(question.value);

  const timeout = rangeInput('audit-timeout', 1000, 120000, 30000);
  const concurrency = rangeInput('audit-concurrency', 1, 20, 3);
  const maxDuration = rangeInput('audit-duration', 10, 3600);
  const maxDepth = rangeInput('audit-max-depth', 0, 10000);
  const depthField = labelInput(t('Crawl depth limit'), maxDepth,
    '0 collects only starting URLs. Sitemaps can supply more starting URLs. Clear a shown limit to remove it for this audit.');
  const crawlControls = el('div', { class: 'run-crawl-fields' }, labelInput(t('Concurrent requests'), concurrency),
    labelInput(t('Crawl time limit (seconds)'), maxDuration, t('Optional. Leave blank for the configured default.')), depthField);
  const editorial = crawlReview(sync);
  const signIn = toggle(t('Sign in for this crawl'), 'audit-sign-in',
    t('Only for sites you are authorized to access. Uses a new Chromium window for one origin.'));
  const marker = el('input', { id: 'signed-in-element', placeholder: '#account-menu', maxlength: 81, dir: 'ltr' });
  const approve = toggle(t('I authorize access for this run'), 'approve-sign-in');
  const approvedOrigin = el('bdi', { dir: 'ltr' });
  approve.label.querySelector('strong').append(' · ', approvedOrigin);
  const privateFields = el('div', { class: 'stack', hidden: true },
    labelInput(t('Signed-in element'), marker, t('Enter an #id or .class in the HTML of every private page and absent from the login form.')),
    el('small', { class: 'run-hint' }, t('Requires local Playwright. One worker, no rendering, redirects or archives. Reports may contain private content.')),
    approve.label);
  const signInSection = el('div', { class: 'run-browser' }, signIn.label, privateFields);
  const networkSection = disclosure(t('Fetch and crawl settings'), el('div', { class: 'stack' },
    labelInput(t('Request timeout (milliseconds)'), timeout), crawlControls));
  for (const [field, key] of [[concurrency, 'concurrency'], [timeout, 'timeout'], [maxDuration, 'maxDuration'], [maxDepth, 'maxDepth']]) {
    if (query.has(key)) field.value = query.get(key);
  }
  if (query.has('maxPages')) maxPages.value = query.get('maxPages');
  networkSection.open = ['timeout', 'concurrency', 'maxDuration', 'maxDepth'].some((key) => query.has(key));

  const memoryMode = el('select', { id: 'audit-memory-mode', 'aria-describedby': 'audit-memory-hint' },
    el('option', { value: 'auto' }, t('Automatic')), el('option', { value: 'custom' }, t('Custom')));
  const memory = el('input', { id: 'audit-memory', type: 'number', min: 2.5, step: 'any',
    inputmode: 'decimal', required: true, value: '2.5' });
  const memoryField = labelInput(t('Maximum memory (GiB)'), memory, t('Minimum 2.5 GiB.'));
  const memoryHint = el('p', { class: 'run-hint', id: 'audit-memory-hint' });
  const memorySection = disclosure(t('Advanced settings'), el('div', { class: 'run-memory' },
    labelInput(t('Sonjoo memory'), memoryMode), memoryField, memoryHint));
  const memorySummary = el('span');
  const memoryPlan = term(t('Memory limit'), memorySummary);

  function restoreMemory(gib) {
    const custom = Number.isFinite(gib) && gib >= 2.5;
    memoryMode.value = custom ? 'custom' : 'auto';
    memory.value = custom ? gib : 2.5;
    if (custom) memorySection.open = options.open = true;
  }

  targetPanel.append(el('div', { class: 'run-browser' }, chromium.label, browserHelp),
    ai, searchConsole.panel, el('a', { class: 'run-jump', href: '#audit-review-title' }, t('Review and run'), icon('arrow', 16)));
  const advancedSlot = el('div', { class: 'run-profile-advanced' });
  const options = el('details', { class: 'run-options run-disclosure',
    open: questionSection.open || networkSection.open || mobile.input.checked || interaction.input.checked },
    el('summary', { title: t('Rendering, evidence, crawl limits and rules') }, el('span', {}, t('Checks and collection'))),
    settingsSearch(), extras, el('div', { class: 'run-evidence' }, sitemaps.label, capture.label, storageLabel, warc.label),
    signInSection, editorial.panel, questionSection, networkSection, memorySection, advancedSlot);

  const save = toggle(t('Save report to history'), 'audit-save', t('Saved reports support comparisons and recurring crawls.'));
  save.input.checked = query.get('save') !== 'false';
  const scopeSummary = el('span');
  const planMode = el('strong', { class: 'run-plan-mode' });
  const planAddress = el('bdi', { dir: 'ltr' });
  const planTarget = el('p', { class: 'run-plan-target' }, planAddress,
    el('a', { href: '#audit-address', 'aria-label': t('Edit starting address') }, t('Edit')));
  const scopeHint = el('p', { class: 'run-hint' });
  const evidenceSummary = el('span');
  const reviewPlan = term(t('AI content review'), editorial.summary);
  const evidencePlan = term(t('Keep evidence'), evidenceSummary);
  const collectionSummary = el('span');
  const ruleSummary = el('span');
  const profileSummary = el('span');
  const extractionSummary = el('span');
  const extractionPlan = term(t('Custom extraction'), extractionSummary);
  const submit = el('button', { type: 'submit', class: 'button primary run-submit', id: 'run-audit' }, t('Run audit'));
  const cancelImport = el('button', { type: 'button', hidden: true }, t('Cancel') + ' · Search Console');
  const fieldError = statusMessage('run-feedback run-error', 'alert');
  fieldError.id = 'audit-input-error';
  const infoError = statusMessage('run-feedback run-notice', 'status');
  const restoreError = statusMessage('run-feedback run-notice', 'status');
  const activeNotice = statusMessage('run-feedback run-notice', 'status');
  const review = el('aside', { class: 'run-review', 'aria-labelledby': 'audit-review-title' },
    el('h2', { id: 'audit-review-title', tabindex: -1 }, t('Run plan')),
    el('div', { class: 'run-intent', 'aria-live': 'polite' }, planMode, planTarget, scopeHint),
    el('dl', { class: 'run-plan' }, term(t('Scope'), scopeSummary), term(t('Collection'), collectionSummary),
      term(t('Search Console'), searchConsole.summary), evidencePlan, reviewPlan,
      term(t('Rules'), ruleSummary), term(t('Crawl profile'), profileSummary), memoryPlan, extractionPlan),
    save.label, el('p', { class: 'run-temporary run-hint' }, t('An unsaved report stays available for up to 15 minutes or until another audit starts.')),
    fieldError, submit, cancelImport);
  const form = el('form', { class: 'run-setup', id: 'audit-setup' },
    el('div', { class: 'run-editor' }, targetPanel, options), review);
  form.noValidate = true;
  main.append(pageHeader({ title: welcome ? t('What would you like to audit?') : t('New audit'),
    description: t('Only audit sites you have permission to check.') }),
    activeNotice, infoError, restoreError, form);

  const controls = new Map([
    [maxPages, 'maxPages'], [concurrency, 'concurrency'], [timeout, 'timeout'], [maxDuration, 'maxDuration'], [maxDepth, 'maxDepth'],
    [textarea, 'urlList'], [file, 'urlList'], [question, 'question'], [save.input, 'save'], [chromium.input, 'measureCwv'],
    [recordText.input, 'recordText'], [sitemaps.input, 'discoverSitemaps'], [mobile.input, 'mobile'], [budget.count, 'mobileBudget'], [budget.all, 'mobileBudget'], [interaction.input, 'simulateInteraction'],
  ]);
  const requestOverrides = new Map([
    ['maxPages', 'maxPages'], ['concurrency', 'concurrency'], ['timeout', 'timeout'], ['maxDuration', 'maxDuration'], ['maxDepth', 'maxDepth'],
    ['question', 'question'], ['save', 'save'], ['render', 'measureCwv'], ['discoverSitemaps', 'discoverSitemaps'],
    ['mobile', 'mobile'], ['mobileBudget', 'mobileBudget'], ['simulateInteraction', 'simulateInteraction'], ['mode', 'mode'], ['crawl', 'mode'],
  ]);
  if (!restoreAudit) {
    for (const [parameter, key] of requestOverrides) if (query.has(parameter)) manual.add(key);
  }
  if (mode === 'list' && query.get('fromLogs') === '1') {
    textarea.value = sessionStorage.getItem('logAuditUrls') ?? '';
    sessionStorage.removeItem('logAuditUrls');
    manual.add('urlList');
  }
  const initialMode = mode;
  let configuration;
  function showConfiguration(config, categories) {
    configuration = auditConfigurationFields(config, categories, { ciDefaults: defaults?.ci, temporary: true, change: sync });
    advancedSlot.replaceChildren(...configuration.sections);
  }
  showConfiguration();

  function applyProfile(profile, { reset = false } = {}) {
    if (reset) {
      manual.clear();
      file.value = '';
    }
    if (profile?.sourceAuditId || selectedProfile?.sourceAuditId) {
      restoreMemory(profile?.config?.crawler?.memory_budget_bytes / 2 ** 30);
    }
    if (profile !== selectedProfile) editorial.invalidate();
    selectedProfile = profile;
    if (!manual.has('recordText')) recordText.input.checked = Boolean(profile?.config?.crawler?.record_text);
    const values = profile?.options ?? {};
    const apply = (key, write) => { if (!manual.has(key)) write(values[key]); };
    apply('mode', () => {
      mode = values.sitemapOnly ? 'sitemap' : profile ? profileScope(values) : initialMode;
      form.querySelector(`input[name="audit-mode"][value="${mode}"]`).checked = true;
    });
    for (const [field, key, initial] of [[maxPages, 'maxPages', defaults?.maxPages ?? ''], [concurrency, 'concurrency', 3],
      [timeout, 'timeout', 30000], [maxDuration, 'maxDuration', ''], [question, 'question', ''], [textarea, 'urlList', '']]) {
      apply(key, (value) => { field.value = value ?? initial; });
    }
    apply('mobileBudget', budget.restore);
    apply('maxDepth', (value) => {
      maxDepth.value = (Object.hasOwn(values, 'maxDepth') ? value : profile?.config?.crawler?.max_depth) ?? '';
    });
    for (const [field, key, initial] of [[sitemaps.input, 'discoverSitemaps', defaults?.discoverSitemaps ?? false],
      [mobile.input, 'mobile', false], [interaction.input, 'simulateInteraction', false], [save.input, 'save', true]]) {
      apply(key, (value) => { field.checked = value ?? initial; });
    }
    apply('measureCwv', () => {
      wantsChromium = profileRendering(values, defaults?.measureCwv);
      chromium.input.checked = wantsChromium;
      if (!findingInfo) setMessage(infoError, wantsChromium && capabilities?.browserRender === false ? t('Chromium rendering is unavailable. This audit will use HTTP responses.') : '');
    });
    showConfiguration(profile?.config, values.categories);
    if (maxDepth.value !== '') options.open = networkSection.open = true;
    sync();
  }

  function chooseProfile() {
    profileFailed = false;
    profileStatus.textContent = '';
    const candidate = profileSelect.value === 'recorded' ? frozenProfile : profileRows.find((profile) => String(profile.id) === profileSelect.value);
    applyProfile(candidate, { reset: true });
  }
  profileSelect.onchange = chooseProfile;

  function loadProfiles(immediate = false) {
    if (restoreRun || restoreList && !restoreAudit) return;
    const website = normalizeWebsiteAddress(targetUrl.value);
    const origin = website && new URL(website).origin;
    if (profileOrigin === origin) return;
    profileOrigin = origin;
    const token = ++profileSerial;
    clearTimeout(profileTimer);
    profileRows = [];
    profileLoading = Boolean(origin);
    profileFailed = false;
    profileControls.hidden = !origin;
    profileLink.hidden = !origin;
    if (website) profileLink.href = profileHref(website);
    profileSelect.replaceChildren(el('option', { value: '' }, t('Application defaults')));
    if (frozenProfile?.origin === origin) {
      profileSelect.add(new Option(frozenProfile.name, 'recorded', false, selectedProfile === frozenProfile));
    }
    profileSelect.disabled = profileLoading;
    profileStatus.textContent = origin ? t('Checking for saved crawl profiles…') : '';
    if (selectedProfile && selectedProfile.origin !== origin) applyProfile();
    sync();
    if (!origin) return;
    const load = async () => {
      try {
        const found = await loadCrawlProfiles(website);
        if (token !== profileSerial) return;
        profileRows = found;
        for (const profile of found) profileSelect.add(new Option(profileLabel(profile), String(profile.id)));
        const explicit = requestedProfile && normalizeWebsiteAddress(query.get('url') ?? '')
          && new URL(normalizeWebsiteAddress(query.get('url'))).origin === origin;
        const picked = selectedProfile?.sourceAuditId ? selectedProfile
          : explicit ? found.find((profile) => String(profile.id) === requestedProfile)
            : found.find(({ isDefault }) => isDefault);
        profileSelect.value = picked?.sourceAuditId ? 'recorded' : picked ? String(picked.id) : '';
        profileStatus.textContent = explicit && !picked
          ? t('The requested profile is unavailable. Select another profile or run with application defaults.')
          : picked ? '' : found.length ? t('This site has no default profile.') : t('No crawl profiles saved for this site.');
        applyProfile(picked);
      } catch {
        if (token !== profileSerial) return;
        profileFailed = !selectedProfile?.sourceAuditId;
        if (selectedProfile?.sourceAuditId) profileSelect.value = 'recorded';
        profileStatus.textContent = t('Crawl profiles could not be loaded. Change the website URL or retry.');
        const retry = el('button', { type: 'button', class: 'button lib-small-button', onclick: () => { profileOrigin = undefined; loadProfiles(true); } }, t('Retry profiles'));
        profileStatus.append(' ', retry);
      } finally {
        if (token === profileSerial) {
          profileLoading = false;
          profileSelect.disabled = false;
          sync();
        }
      }
    };
    if (immediate) load();
    else profileTimer = setTimeout(load, 220);
  }

  function sync() {
    const customMemory = memoryMode.value === 'custom';
    memoryMode.disabled = restoring || starting;
    memoryField.hidden = !customMemory;
    memory.disabled = !customMemory || restoring || starting;
    memoryHint.textContent = customMemory
      ? t('This limit applies only to this audit. Sonjoo may use less when other apps need memory. Browser memory is separate.')
      : t('Sonjoo adjusts to available memory as the audit runs. Browser memory is separate.');
    memoryPlan.hidden = !customMemory;
    memorySummary.textContent = memoryIssue() ? t('Check the limit') : `${memory.valueAsNumber} GiB`;
    const listing = mode === 'list';
    const crawling = mode !== 'single';
    const discoverLinks = mode === 'crawl';
    const fileSelected = listing && Boolean(file.files[0]);
    signInSection.hidden = !discoverLinks;
    const privateRun = discoverLinks && signIn.input.checked;
    privateFields.hidden = !privateRun;
    editorial.panel.hidden = privateRun || !discoverLinks || !recordText.input.checked;
    reviewPlan.hidden = !editorial.showSummary();
    concurrency.disabled = privateRun;
    concurrency.closest('label').hidden = privateRun;
    searchConsole.panel.hidden = searchConsole.summary.closest('div').hidden = privateRun;
    const rendering = !privateRun && chromium.input.checked && !chromium.input.disabled;
    chromium.label.hidden = privateRun;
    browserHelp.hidden = privateRun || capabilities?.browserRender === true;
    planMode.textContent = modes.find(([key]) => key === mode)[1];
    const destination = listing ? '' : normalizeWebsiteAddress(targetUrl.value);
    const origin = safeAddress(destination) ? new URL(destination).origin : '';
    if (origin !== approvedOrigin.textContent) approve.input.checked = false;
    approvedOrigin.textContent = origin;
    planAddress.title = destination;
    planAddress.textContent = destination;
    if (/%[89a-f]/i.test(destination)) {
      try {
        const readable = decodeURI(destination);
        if (!/[\p{Cc}\p{Bidi_Control}]/u.test(readable)) planAddress.textContent = readable;
      } catch { /* Keep the original URL when an escape is incomplete. */ }
    }
    planTarget.hidden = !planAddress.textContent;
    scopeHint.textContent = {
      single: t('Check one URL. Site-wide checks need a website crawl.'),
      crawl: t('Follow internal links from your starting page.'),
      sitemap: t('Check pages listed in the sitemap without following their links.'),
      list: t('Check only the URLs you provide. Links will not expand the list.'),
    }[mode];
    targetField.hidden = listing && !profileOrigin;
    listFields.hidden = !listing;
    targetUrl.disabled = targetField.hidden || restoring;
    textarea.disabled = !listing || fileSelected || restoring;
    file.disabled = !listing || restoring;
    removeFile.hidden = !fileSelected;
    limitField.hidden = !crawling || listing;
    targetField.querySelector('.run-hint').textContent = mode === 'sitemap'
      ? t('Enter the full URL of one XML sitemap or sitemap index. Links on listed pages do not expand the crawl.')
      : mode === 'single' ? t('Enter the exact page you want to check.')
      : t('A domain or a full page URL.');
    decrease.setAttribute('aria-disabled', String(maxPages.valueAsNumber <= Number(maxPages.min)));
    increase.setAttribute('aria-disabled', String(maxPages.valueAsNumber >= Number(maxPages.max)));
    crawlControls.hidden = !crawling;
    depthField.hidden = !discoverLinks;
    maxDepth.disabled = !discoverLinks;
    mobile.label.hidden = capabilities?.mobileParity !== true;
    budget.sync(crawling && rendering && !mobile.label.hidden && mobile.input.checked);
    interaction.label.hidden = crawling || capabilities?.simulateInteraction !== true;
    extras.hidden = !rendering || (mobile.label.hidden && interaction.label.hidden);
    chromiumHint.textContent = discoverLinks ? t('Follow JavaScript links and measure browser performance.')
      : t('Include JavaScript content and browser measurements.');
    ai.hidden = privateRun || !crawling;
    capture.label.hidden = privateRun || !crawling;
    warc.label.hidden = storageLabel.hidden = privateRun || !crawling || !capture.input.checked;
    sitemaps.label.hidden = privateRun || !discoverLinks;
    sitemaps.input.disabled = !discoverLinks;
    const lines = textarea.value.split(/\r?\n/).filter((line) => line.trim()).length;
    scopeSummary.textContent = listing
      ? fileSelected ? t('URLs from CSV') : lines ? t(lines === 1 ? '{count} URL entry' : '{count} URL entries', { count: lines }) : t('URL list')
      : mode === 'single' ? t('One page') : t('Up to {count} pages', { count: maxPages.value || '—' });
    if (discoverLinks && maxDepth.value !== '') {
      scopeSummary.textContent += maxDepth.valueAsNumber === 0 ? t(', starting URLs only')
        : t(', crawl depth limit {depth}', { depth: maxDepth.value });
    }
    const kept = [!privateRun && recordText.input.checked && t('Page text'), !privateRun && capture.input.checked && t('Private captures'),
      !privateRun && capture.input.checked && warc.input.checked && 'WARC'].filter(Boolean);
    evidencePlan.hidden = !crawling;
    evidenceSummary.textContent = !privateRun && capture.input.checked && !save.input.checked
      ? t('Private captures need a saved report') : kept.join(', ') || t('Off');
    const collection = privateRun ? t('Private · browser sign-in') : rendering ? t('Chromium rendering') : t('HTTP responses');
    collectionSummary.textContent = discoverLinks && !privateRun && sitemaps.input.checked ? t('{collection}, XML sitemaps', { collection }) : collection;
    const categories = configuration?.categories().length ?? 0;
    const ruleChanges = configuration?.changed().rules;
    const narrowed = selectedProfile?.config?.rules?.enable?.some((pattern) => pattern !== '*')
      || selectedProfile?.config?.rules?.disable?.length || ruleChanges?.enable || ruleChanges?.disable;
    ruleSummary.textContent = categories
      ? t(categories === 1 ? '{count} selected category' : '{count} selected categories', { count: categories })
      : narrowed ? t('Selected rule patterns') : t('All categories');
    profileSummary.textContent = selectedProfile?.name ?? t('Application defaults');
    const extractionCount = selectedProfile?.config?.custom?.extract?.length ?? 0;
    extractionPlan.hidden = extractionCount === 0;
    extractionSummary.textContent = t(extractionCount === 1 ? '{count} rule' : '{count} rules', { count: extractionCount });
    review.querySelector('.run-temporary').hidden = save.input.checked;
    submit.disabled = starting || restoring || profileLoading || profileFailed || Boolean(activeRun) || findingInfo || !defaults;
    submit.textContent = starting ? t('Starting…') : t('Run audit');
  }

  function showError(message, input) {
    if (invalidInput) {
      invalidInput.removeAttribute('aria-invalid');
      const descriptions = (invalidInput.getAttribute('aria-describedby') ?? '').split(/\s+/).filter((id) => id && id !== fieldError.id);
      if (descriptions.length) invalidInput.setAttribute('aria-describedby', descriptions.join(' '));
      else invalidInput.removeAttribute('aria-describedby');
    }
    invalidInput = input;
    const adjacent = input?.closest('.run-field, .run-toggle, .run-google');
    if (input === memory) memoryField.after(fieldError);
    else (adjacent ?? submit).before(fieldError);
    setMessage(fieldError, message);
    if (!message) return;
    if (input) {
      for (let section = input.closest('details'); section; section = section.parentElement.closest('details')) {
        section.open = true;
      }
      input.setAttribute('aria-invalid', 'true');
      input.setAttribute('aria-describedby', [input.getAttribute('aria-describedby'), fieldError.id].filter(Boolean).join(' '));
      input.focus();
    } else fieldError.focus();
  }

  function memoryIssue() {
    const gib = memory.valueAsNumber;
    // A decimal just below 2.5 can round up in valueAsNumber, even in exponent notation.
    const roundedUp = gib === 2.5 && memory.value.replace('.', '').replace(/^0+/, '').startsWith('24');
    if (!Number.isFinite(gib) || gib < 2.5 || roundedUp) return t('Enter at least 2.5 GiB or choose Automatic.');
    if (gib >= 2 ** 34) return t('This memory limit is too large. Enter a smaller value in GiB.');
    return null;
  }

  function fieldIssue(field, name, required) {
    if (!required && field.value === '' && !field.validity.badInput) return null;
    const value = field.valueAsNumber;
    if (Number.isInteger(value) && value >= Number(field.min) && value <= Number(field.max)) return null;
    return t('{name} must be a whole number between {min} and {max}.', { name, min: field.min, max: field.max });
  }

  removeFile.addEventListener('click', () => {
    file.value = '';
    manual.add('urlList');
    sync();
    textarea.focus();
  });
  form.addEventListener('change', (event) => {
    if (event.target.name === 'audit-mode') {
      mode = event.target.value;
      manual.add('mode');
    }
    sync();
  });
  form.addEventListener('input', (event) => {
    if (!fieldError.hidden) showError('');
    if (controls.has(event.target)) manual.add(controls.get(event.target));
    if (event.target === chromium.input) wantsChromium = chromium.input.checked;
    if (event.target !== editorial.approve) editorial.invalidate();
    if (event.target !== approve.input) approve.input.checked = false;
    if (event.target === targetUrl) loadProfiles();
    sync();
  });

  form.addEventListener('submit', async (event) => {
    event.preventDefault();
    if (submit.disabled) return;
    showError('');
    const privateRun = mode === 'crawl' && signIn.input.checked;
    if (privateRun && (!/^[.#][a-zA-Z_][a-zA-Z0-9_-]{0,79}$/.test(marker.value.trim()) || !approve.input.checked)) {
      options.open = true;
      showError(t('Enter an #id or .class and authorize this private crawl.'), marker);
      return;
    }
    const listMode = mode === 'list';
    const upload = listMode ? file.files[0] : null;
    const normalized = listMode ? '' : normalizeWebsiteAddress(targetUrl.value);
    if (!listMode && (!normalized || normalized.length > 2048)) {
      showError(t('Enter an HTTP or HTTPS address of up to 2,048 characters.'), targetUrl);
      return;
    }
    if (listMode && !upload && !textarea.value.trim()) {
      showError(t('Paste at least one URL or upload a CSV.'), textarea);
      return;
    }
    if (upload?.size > MAX_BODY_BYTES) {
      showError(t('Choose a CSV smaller than 2 MiB.'), file);
      return;
    }
    const numericInputs = [[timeout, t('Request timeout'), false]];
    if (!budget.count.disabled) numericInputs.push([budget.count, t('Mobile attempts'), true]);
    if (!privateRun && mode !== 'single' && capture.input.checked) {
      if (!save.input.checked) {
        showError(t('Save this report to keep private captures, or turn off Keep private page evidence in Checks and collection.'), save.input);
        return;
      }
      numericInputs.push([storage, t('Capture limit'), true]);
    }
    if (mode === 'sitemap') numericInputs.push([maxPages, t('Page limit'), true]);
    if (mode === 'crawl') numericInputs.push([maxPages, t('Page limit'), true], [maxDepth, t('Crawl depth limit'), false]);
    if (mode !== 'single' && !privateRun) numericInputs.push([concurrency, t('Concurrent requests'), false]);
    if (mode !== 'single') numericInputs.push([maxDuration, t('Crawl time limit (seconds)'), false]);
    for (const [input, label, required] of numericInputs) {
      const issue = fieldIssue(input, label, required);
      if (issue) {
        showError(issue, input);
        return;
      }
    }
    if (memoryMode.value === 'custom' && memoryIssue()) {
      showError(memoryIssue(), memory);
      return;
    }
    starting = true;
    sync();
    const measureCwv = !privateRun && !chromium.input.disabled && chromium.input.checked;
    const settings = { crawl: mode !== 'single', measureCwv, save: save.input.checked,
      timeout: timeout.valueAsNumber || 30000 };
    if (memoryMode.value === 'custom') settings.memoryGiB = memory.valueAsNumber;
    else if (selectedProfile?.sourceAuditId) settings.memoryGiB = null;
    if (selectedProfile?.sourceAuditId) settings.sourceAuditId = selectedProfile.sourceAuditId;
    else if (selectedProfile) settings.profileId = selectedProfile.id;
    else settings.useSiteProfile = false;
    if (question.value.trim()) settings.question = question.value.trim();
    else if (selectedProfile?.options.question) settings.question = null;
    if (mode !== 'list' && selectedProfile?.options.urlList) settings.urlList = null;
    if (mode === 'sitemap') {
      settings.sitemapOnly = true;
      settings.maxPages = maxPages.valueAsNumber;
    }
    if (mode === 'crawl') {
      settings.maxPages = maxPages.valueAsNumber;
      settings.discoverSitemaps = sitemaps.input.checked;
      if (maxDepth.value !== '') settings.maxDepth = maxDepth.valueAsNumber;
      else if (manual.has('maxDepth') || selectedProfile?.options.maxDepth != null) settings.maxDepth = null;
    }
    if (settings.crawl) {
      settings.concurrency = concurrency.valueAsNumber || 3;
      if (maxDuration.value) settings.maxDuration = maxDuration.valueAsNumber;
      else if (selectedProfile?.options.maxDuration) settings.maxDuration = null;
      if (!privateRun && capture.input.checked) {
        settings.captureMiB = storage.valueAsNumber;
        settings.warc = warc.input.checked;
      }
    }
    if (measureCwv) {
      if (!mobile.label.hidden) settings.mobile = mobile.input.checked;
      if (!budget.panel.hidden) settings.mobileBudget = budget.value();
      if (!interaction.label.hidden) settings.simulateInteraction = interaction.input.checked;
    }
    const configPatch = configuration.changed();
    const keepText = settings.crawl && !privateRun && recordText.input.checked;
    if (keepText || selectedProfile?.config?.crawler?.record_text) (configPatch.crawler ??= {}).record_text = Boolean(keepText);
    if (Object.keys(configPatch).length) settings.config = configPatch;
    const categories = configuration.categories();
    if (categories.length || selectedProfile?.options.categories?.length) settings.categories = categories;
    try {
      if (listMode) {
        settings.urlList = upload ? await upload.text() : textarea.value;
        settings.listFormat = upload ? 'csv' : 'text';
      } else settings.url = normalized;
      try { settings.auditReview = editorial.input(normalized); }
      catch (error) { options.open = true; showError(error.message, editorial.approve); return; }
      if (privateRun) {
        settings.browserSignIn = { origin: new URL(normalized).origin, authorized: true, marker: marker.value.trim() };
        settings.concurrency = 1;
        settings.discoverSitemaps = false;
        approve.input.checked = false;
      }
      try { if (!privateRun) settings.searchConsole = await searchConsole.input(); }
      catch (error) { showError(error.message, searchConsole.field); return; }
      const body = JSON.stringify(settings);
      if (new TextEncoder().encode(body).length > MAX_BODY_BYTES) {
        showError(t('Use smaller files. The request must fit within 2 MiB.'), settings.searchConsole ? searchConsole.field : upload ? file : textarea);
        return;
      }
      const controller = new AbortController();
      cancelImport.hidden = settings.searchConsole?.method !== 'google';
      cancelImport.onclick = () => controller.abort();
      const started = await startAudit(body, '/api/runs', controller.signal);
      if (!started) {
        queueMicrotask(() => submit.focus());
        return;
      }
      const { runId, run } = started;
      if (run) announceRun(run);
      location.assign(activityHref(runId, true));
    } catch (failure) {
      if (failure.name === 'AbortError') {
        showError(t('Cancelled'), searchConsole.field);
        return;
      }
      if (failure.code === 'search-console') {
        if (failure.status === 401) searchConsole.refresh();
        showError(failure.message, searchConsole.field);
        return;
      }
      if (failure.status === 409 && failure.details?.currentRun?.runId) {
        showError(t('An audit is already running. View it in Activity before starting another audit.'));
        setMessage(activeNotice, t('An audit is already running.'),
          buttonLink(t('View activity'), activityHref(failure.details.currentRun.runId)));
        return;
      }
      if (failure.details?.option === 'memoryGiB') {
        starting = false;
        sync();
        showError(t('Enter a supported limit of at least 2.5 GiB or choose Automatic.'), memory);
        return;
      }
      const invalid = failure.details?.invalidRows ?? [];
      const samples = invalid.slice(0, 3).map((row) => `Row ${row.row}: ${row.reason ?? row.value}`).join(' ');
      showError([failure.message, samples].filter(Boolean).join(' '), invalid.length ? (upload ? file : textarea) : null);
    } finally {
      cancelImport.hidden = true;
      cancelImport.onclick = null;
      starting = false;
      sync();
    }
  });

  function updateActive(run) {
    const next = run?.status === 'running' ? run : null;
    if (next?.runId === activeRun?.runId) return;
    activeRun = next;
    setMessage(activeNotice, next ? `Audit running on ${next.url ?? 'the current target'}.` : '',
      next ? buttonLink(t('View activity'), activityHref(next.runId)) : null);
    sync();
  }
  subscribeRun(updateActive);

  function fillFromRun(run) {
    const args = run.args ?? {};
    mode = args.sitemapOnly ? 'sitemap' : args.seedUrls?.length ? 'list' : args.crawl ? 'crawl' : 'single';
    form.querySelector(`input[name="audit-mode"][value="${mode}"]`).checked = true;
    targetUrl.value = args.url ?? run.url ?? '';
    textarea.value = args.seedUrls?.join('\n') ?? '';
    maxPages.value = args.maxPages ?? defaults?.maxPages ?? '';
    concurrency.value = args.concurrency ?? 3;
    timeout.value = args.timeout ?? 30000;
    maxDuration.value = args.maxDuration ?? '';
    maxDepth.value = args.maxDepth ?? '';
    restoreMemory(args.memoryGiB);
    if (maxDepth.value !== '') options.open = networkSection.open = true;
    question.value = args.question ?? '';
    questionSection.open = Boolean(question.value);
    mobile.input.checked = args.mobile === true;
    budget.restore(args.mobileBudget);
    interaction.input.checked = args.simulateInteraction === true;
    save.input.checked = args.save !== false;
    wantsChromium = args.measureCwv === true;
    sitemaps.input.checked = args.discoverSitemaps === true;
  }

  async function loadOptions() {
    findingInfo = true;
    sync();
    try {
      const info = await getInfo();
      capabilities = info.capabilities ?? {};
      defaults = info.auditDefaults;
      configuration.setDefaults(defaults.ci);
      chromium.input.disabled = false;
      if (!restoreRun && !restoreAudit) {
        const values = selectedProfile?.options ?? {};
        if (!manual.has('maxPages')) maxPages.value = values.maxPages ?? defaults.maxPages;
        if (!manual.has('discoverSitemaps')) {
          sitemaps.input.checked = values.discoverSitemaps ?? defaults.discoverSitemaps;
        }
        if (!manual.has('measureCwv')) {
          wantsChromium = profileRendering(values, defaults.measureCwv);
        }
      }
      chromium.input.checked = wantsChromium;
      browserHelp.textContent = t('Chromium is unavailable. HTTP checks can still run; browser evidence will be unavailable.');
      setMessage(infoError, wantsChromium && capabilities?.browserRender === false ? t('Chromium rendering is unavailable.') : '');
    } catch {
      chromium.input.checked = false;
      browserHelp.textContent = t('Chromium availability could not be determined.');
      const retry = el('button', { type: 'button', class: 'button' }, t('Retry loading settings'));
      retry.addEventListener('click', () => { retry.disabled = true; loadOptions(); });
      setMessage(infoError, t('Audit defaults could not be loaded.'), retry);
    } finally {
      findingInfo = false;
      sync();
    }
  }

  sync();
  if (restoring) {
    const restore = restoreAudit ? api(`/api/audits/${encodeURIComponent(sourceAuditId)}`).then(({ audit, result }) => {
      const settings = audit?.run?.effectiveOptions;
      if (!settings) throw new Error(t('This audit does not contain recorded settings.'));
      targetUrl.value = settings.url ?? audit.startUrl ?? result.url;
      const origin = new URL(targetUrl.value).origin;
      const options = { ...settings, measureCwv: settings.measureCwv ?? false,
        discoverSitemaps: settings.discoverSitemaps ?? result?.run?.discoverSitemaps
          ?? audit.run.effectiveConfig?.crawler?.discover_sitemaps ?? false,
        urlList: settings.seedUrls?.length ? settings.seedUrls.join('\n') : settings.urlList };
      frozenProfile = { sourceAuditId, origin, name: 'Recorded audit settings', options,
        config: audit.run.effectiveConfig };
      applyProfile(frozenProfile);
    }) : restoreRun ? api(`/api/runs/${encodeURIComponent(replayId)}`).then(fillFromRun)
      : api(`${listSource}/crawl?limit=1`).then(({ scope }) => {
        if (!Array.isArray(scope?.seeds)) throw new Error(t('The previous URL list could not be restored.'));
        textarea.value = scope.seeds.join('\n');
      });
    restore.catch(() => setMessage(restoreError, t('The previous scope could not be restored. Enter the target again.'))).finally(() => {
      restoring = false;
      loadOptions();
      if (restoreAudit) loadProfiles(true);
    });
  } else {
    loadOptions();
    loadProfiles(true);
  }
}

const preparingReport = 'Preparing the report…';

function resourceLines(sample) {
  if (!sample) return [];
  const { cpu, memory: mem } = sample;
  const lines = [];
  if (Number.isFinite(cpu.sonjooPercent)) {
    const readings = [['Sonjoo', cpu.sonjooPercent], ['Browser', cpu.browserPercent], [t('Combined'), cpu.combinedPercent]]
      .filter(([, value]) => Number.isFinite(value)).map(([name, value]) => name + ' ' + value + '%');
    lines.push('CPU · ' + readings.join(' · ') + ' · 100% per core');
  }
  if (Number.isFinite(mem.processBytes)) {
    const size = n => (n / 2 ** 20).toLocaleString(undefined, { maximumFractionDigits: 1 }) + ' MiB';
    const policy = mem.policy === 'custom' ? 'Custom maximum ' + mem.maximumBytes / 2 ** 30 + ' GiB' : t('Automatic');
    const peak = Number.isFinite(mem.peakSampledBytes) ? ' · Sampled peak ' + size(mem.peakSampledBytes) : '';
    lines.push('Sonjoo ' + mem.accounting + ' ' + size(mem.processBytes) + peak + ' · Browser memory excluded',
      'Memory budget · ' + policy + ' · ' + size(mem.reservedBytes) + ' reserved of ' + size(mem.effectiveBytes)
      + (mem.reductionPending ? ' · Target ' + size(mem.targetBytes) : ''));
    if (mem.reductionPending) lines.push('Budget reduction pending until live reservations fit the target.');
  }
  return lines;
}

function displayProgress(run) {
  if (run.activity) return run.activity;
  if (run.phase === 'crawling') {
    if (run.crawlEvent?.event === 'waiting') {
      const seconds = Math.ceil((run.crawlEvent.waitMs ?? 0) / 1000);
      return `Retry scheduled in ${seconds}s after HTTP ${run.crawlEvent.status}.`;
    }
    return 'Collecting URLs and fetching pages…';
  }
  return t('Running SEO checks…');
}

const terminal = {
  complete: [t('Audit complete'), t('Report ready')],
  cancelled: [t('Audit cancelled'), t('Cancelled')],
  error: [t('Audit failed'), t('Failed')],
};
const validationTerminal = {
  complete: [t('Validation complete'), t('Report ready')],
  cancelled: [t('Validation cancelled'), 'Cancelled'],
  error: [t('Validation inconclusive'), 'Inconclusive'],
};

export function renderActivity(main, { url }) {
  const requestedId = url.searchParams.get('run');
  const byId = runIdPattern.test(requestedId ?? '');
  const openOnCompletion = byId && url.searchParams.get('open') === 'report';
  let openingReport = false;
  let run = null;
  let checking = false;
  let expired = false;
  let expiry;
  let cancellation = false;
  let identity = '';
  let latestChecks = '';
  let latestDiagnostics = '';
  let stateRevision = 0;
  let elapsedTimer;

  const heading = el('h2', { id: 'activity-heading', tabindex: '-1' });
  const tag = el('span', { class: 'pill activity-tag' });
  const address = el('p', { class: 'activity-url' });
  const message = el('p', { class: 'activity-message', role: 'status', tabindex: '-1' }, t('Loading audit activity…'));
  const elapsed = el('span', { class: 'activity-elapsed', hidden: true });
  const percentage = el('strong', { hidden: true });
  const currentPage = el('p', { class: 'run-hint activity-page' });
  const counts = el('p', { class: 'run-hint activity-counts' });
  const meter = el('progress', { class: 'activity-meter', 'aria-label': t('Pages checked') });
  const scan = el('div', { class: 'activity-scan', 'aria-hidden': 'true' });
  const phaseTrail = el('ol', { class: 'activity-phases', 'aria-label': t('Audit stages') });
  const runNumber = el('bdi');
  const targetValue = el('span');
  const seenValue = el('span');
  const checkedValue = el('span');
  const startValue = el('span');
  const endValue = el('span');
  const fetchedValue = el('span');
  const fetched = term(t('Pages fetched'), fetchedValue);
  const detailPanel = el('aside', { class: 'activity-facts', 'aria-labelledby': 'activity-facts-title' },
    el('h2', { id: 'activity-facts-title' }, t('Run details')),
    el('dl', { class: 'run-plan' }, term(t('Source'), targetValue), term(t('Discovered URLs'), seenValue), fetched, term(t('Pages checked'), checkedValue),
      term(t('Started'), startValue), term(t('Finished'), endValue), term(t('Run ID'), runNumber)));
  const checksContent = el('div', { class: 'activity-results' });
  const checks = el('section', { class: 'activity-checks', 'aria-labelledby': 'activity-checks-title' },
    el('h2', { id: 'activity-checks-title' }, t('Recent checks')), checksContent);
  const feedback = statusMessage('run-feedback run-error', 'alert');
  const openReport = buttonLink(t('Open report'), '/', true);
  const reopen = buttonLink(t('Reopen audit setup'), '/run');
  const cancel = el('button', { type: 'button', class: 'button danger' }, t('Cancel audit'));
  const resources = el('div', { class: 'activity-counts', hidden: true });
  const review = el('div', { hidden: true });
  const diagnostics = el('details', { class: 'activity-counts' });
  const activityCard = el('section', { class: 'activity-card', 'aria-labelledby': 'activity-heading' },
    el('header', { class: 'row' }, heading, tag, elapsed), address, phaseTrail,
    el('div', { class: 'activity-stage' }, message, percentage), meter, scan, counts, currentPage,
    feedback, el('div', { class: 'row activity-actions' }, openReport, reopen, cancel), review, diagnostics);
  const activity = el('div', { class: 'activity-grid' }, activityCard, detailPanel, checks);
  activity.hidden = true;
  const statePanel = el('div', { class: 'activity-empty', role: 'status' }, t('Loading audit activity…'));
  main.append(pageHeader({ title: t('Activity'), actions: el('a', { class: 'button', href: '/schedules' }, icon('schedule'), t('Schedules')) }),
    statePanel, activity);

  function updateElapsed() {
    const started = Date.parse(run?.startedAt);
    elapsed.hidden = !Number.isFinite(started) || run?.status !== 'running';
    if (elapsed.hidden) return;
    const seconds = Math.max(0, Math.floor((Date.now() - started) / 1000));
    const minutes = Math.floor(seconds / 60);
    const text = `${minutes}:${String(seconds % 60).padStart(2, '0')} elapsed`;
    if (elapsed.textContent !== text) elapsed.textContent = text;
  }

  function renderEmpty(title, explanation, action = buttonLink(t('Start a new audit'), '/run', true)) {
    const recoverFocus = statePanel.contains(document.activeElement);
    activity.hidden = true;
    statePanel.hidden = false;
    statePanel.replaceChildren(emptyState(title, explanation, action));
    if (recoverFocus) {
      const stateHeading = statePanel.querySelector('h2');
      stateHeading.tabIndex = -1;
      stateHeading.focus();
    }
  }

  function displayRun(next) {
    if (!next?.runId) return;
    const recoverFocus = statePanel.contains(document.activeElement);
    const previous = run;
    if (previous?.runId !== next.runId) {
      cancellation = false;
    }
    if (previous?.runId !== next.runId || previous.reviewRequested !== next.reviewRequested) {
      review.hidden = !next.reviewRequested;
      review.replaceChildren(...(next.reviewRequested ? [crawlReviewResults(next.runId)] : []));
    }
    run = next;
    runNumber.textContent = run.runId;
    const active = run.status === 'running';
    const finalizing = active && run.activity === preparingReport;
    const done = run.status === 'complete';
    const validation = run.source === 'validation';
    const destinations = validation ? validationTerminal : terminal;
    const name = active ? [validation ? t('Validating fixes') : t('Audit in progress'), t('Live')]
      : done && expired ? [destinations.complete[0], t('Report expired')]
        : (destinations[run.status] ?? [t('Audit activity'), run.status]);
    const messageText = active ? (cancellation ? t('Cancelling audit…') : displayProgress(run))
      : expired ? 'The temporary report is no longer available.'
      : run.error?.message ?? (done ? (run.auditId ? 'The report is saved in audit history.'
        : 'The temporary report is available for up to 15 minutes.')
      : 'You can reopen the setup to run another audit.');
    activity.hidden = false;
    statePanel.hidden = true;
    activity.dataset.runStatus = run.status;
    if (heading.textContent !== name[0]) heading.textContent = name[0];
    if (tag.textContent !== name[1]) tag.textContent = name[1];
    if (address.dataset.url !== (run.url ?? '')) {
      address.dataset.url = run.url ?? '';
      address.hidden = !run.url;
      address.replaceChildren(siteMark(run.url), el('bdi', {}, run.url));
    }
    if (message.textContent !== t(messageText)) message.textContent = t(messageText);
    const lines = resourceLines(run.resources);
    resources.hidden = !lines.length;
    resources.replaceChildren(...lines.map(line => el('p', {}, line)));
    const evidence = run.diagnostics;
    diagnostics.hidden = !evidence && resources.hidden;
    const signature = JSON.stringify(evidence);
    if (!diagnostics.hasChildNodes() || latestDiagnostics !== signature) {
      latestDiagnostics = signature;
      diagnostics.replaceChildren(el('summary', {}, t('Collection details')), resources, ...(evidence ? [collectionDetails(evidence)] : []));
    }
    updateElapsed();
    if (active && elapsedTimer === undefined) elapsedTimer = setInterval(updateElapsed, 1000);
    if (!active && elapsedTimer !== undefined) {
      clearInterval(elapsedTimer);
      elapsedTimer = undefined;
    }
    if (recoverFocus) heading.focus();

    const phases = run.args?.crawl ? [t('Collect pages'), t('Run checks'), t('Report')] : [t('Run checks'), t('Report')];
    const trail = [run.runId, run.phase, run.status, finalizing].join('|');
    if (identity !== trail) {
      identity = trail;
      const phaseIndex = done || finalizing ? phases.length - 1 : run.phase === 'crawling' ? 0 : phases.length - 2;
      phaseTrail.replaceChildren(...phases.map((label, index) => {
        const complete = done || (active && index < phaseIndex);
        const item = el('li', {}, el('span', { 'aria-hidden': 'true' }, complete ? icon('check', 15) : index + 1), label);
        if ((active || done) && index === phaseIndex) item.setAttribute('aria-current', 'step');
        if (complete) item.dataset.finished = 'true';
        return item;
      }));
    }
    const currentUrl = active && !finalizing ? (run.phase === 'crawling' ? run.crawl?.currentUrl : run.pages?.currentUrl) : '';
    currentPage.textContent = currentUrl && currentUrl !== run.url ? currentUrl : '';
    currentPage.hidden = !currentPage.textContent;
    const collecting = run.phase === 'crawling';
    const total = run.pages?.total ?? 0;
    const completed = run.pages?.completed ?? 0;
    const cancelling = cancellation || run.activity?.startsWith('Cancelling');
    meter.hidden = !active || collecting || cancelling || !(total > 0 && (completed > 0 || run.lastCheckedCategory));
    scan.hidden = !active || !meter.hidden;
    scan.classList.toggle('is-cancelling', !!cancelling);
    percentage.hidden = meter.hidden;
    if (!meter.hidden) {
      percentage.textContent = Math.floor(100 * Math.min(completed, total) / total) + '%';
      meter.max = total;
      meter.value = completed;
    }
    counts.hidden = !active || (collecting ? !run.crawl : !total);
    counts.textContent = collecting
      ? t('{found} URLs found · {fetched} pages fetched', { found: run.crawl?.discovered ?? 0, fetched: run.crawl?.crawled ?? 0 })
      : !run.args?.crawl && !completed && evidence?.httpStatus && !run.lastCheckedCategory
        ? t('Page received (HTTP {status}) · Checks pending', { status: evidence.httpStatus })
        : t('{completed} of {total} pages checked', { completed, total })
          + (run.lastCheckedCategory ? ' · ' + t('Last checked: {category}', { category: t(run.lastCheckedCategory) }) : '');
    targetValue.textContent = validation ? t('Fix validation') : run.source === 'schedule' ? t('Scheduled crawl') : t('Manual audit');
    seenValue.textContent = run.crawl?.discovered ?? '—';
    fetched.hidden = run.crawl?.crawled == null;
    fetchedValue.textContent = run.crawl?.crawled ?? '';
    checkedValue.textContent = run.pages?.completed ?? '—';
    startValue.textContent = run.startedAt ? formatDate(run.startedAt) : '—';
    endValue.textContent = run.finishedAt ? formatDate(run.finishedAt) : '—';
    reopen.hidden = active;
    reopen.href = validation && run.baselineAuditId ? reportHref(run.baselineAuditId) + '#fix-queue' : setupHref(run.runId);
    reopen.textContent = validation && run.baselineAuditId ? t('Open original audit') : t('Reopen audit setup');
    openReport.hidden = !done || expired;
    if (done) openReport.href = completedReportHref(run);
    openReport.textContent = validation ? t('Open validation report') : t('Open report');
    const losingCancel = document.activeElement === cancel && !active;
    cancel.hidden = !active;
    if (!active) {
      cancellation = false;
      setMessage(feedback, '');
      if (losingCancel) reopen.focus();
    } else if (previous?.runId !== run.runId) setMessage(feedback, '');
    cancel.disabled = cancellation || run.activity?.startsWith('Cancelling');
    cancel.textContent = cancel.disabled ? t('Cancelling…') : (validation ? t('Cancel validation') : t('Cancel audit'));

    const recent = run.recentRules?.slice(-10).reverse() ?? [];
    const snapshot = JSON.stringify(recent);
    checks.hidden = !recent.length;
    if (recent.length && snapshot !== latestChecks) {
      latestChecks = snapshot;
      const outcomes = { fail: t('Failed'), warn: t('Warning'), pass: t('Passed'), 'not-measured': t('Not measured'), advisory: t('Advisory') };
      checksContent.replaceChildren(table([t('Check'), t('Outcome'), t('Observation')], recent.map((record) => {
        const status = record.advisory && record.status !== 'not-measured' ? 'advisory' : record.status;
        return [
          t(record.ruleName) ?? record.ruleId,
          el('span', { class: 'pill activity-check-status', 'data-outcome': status }, outcomes[status] ?? status),
          t(record.message) ?? '—',
        ];
      }), { label: t('Recent rule results') }));
    }
  }

  function consume(next) {
    if (byId && next?.runId !== requestedId) {
      if (next && run?.runId === requestedId && next.runId !== requestedId && run.status === 'complete' && !run.auditId) {
        expired = true;
        displayRun(run);
      }
      return;
    }
    if (!next?.runId) {
      if (!run && !byId) renderEmpty(t('No audit running'), t('Start an audit to follow its progress here.'),
        el('div', { class: 'row' }, buttonLink(t('New audit'), '/run', true), buttonLink(t('View reports'), '/history')));
      return;
    }
    if (run?.runId === next.runId && run.status !== 'running' && next.status === 'running') return;
    if (run?.runId !== next.runId && run?.startedAt > next.startedAt) return;
    stateRevision++;
    if (run?.runId !== next.runId || next.auditId) expired = false;
    clearTimeout(expiry);
    if (next.status === 'complete' && !next.auditId && next.finishedAt) {
      const remaining = RETENTION_MS - (Date.now() - Date.parse(next.finishedAt));
      if (Number.isFinite(remaining)) {
        if (remaining <= 0) expired = true;
        else expiry = setTimeout(() => { expired = true; displayRun(run); }, remaining);
      }
    }
    if (openOnCompletion && next.status === 'complete' && !expired) {
      if (!openingReport) {
        openingReport = true;
        const path = completedReportHref(next);
        rememberCompletedReport(next, path);
        location.replace(path);
      }
      return;
    }
    displayRun(next);
  }

  async function fetchActivity() {
    if (checking) return;
    checking = true;
    const requestedRevision = stateRevision;
    try {
      const current = byId ? await api(`/api/runs/${encodeURIComponent(requestedId)}`) : (await api('/api/runs/current')).run;
      if (requestedRevision === stateRevision) consume(current);
    } catch (error) {
      if (requestedRevision !== stateRevision) return;
      if (!run) {
        if (error.status === 404) renderEmpty(t('Audit no longer available'), t('Open the saved report in Reports or start a new audit.'));
        else renderEmpty(t('Could not load activity'), error.message,
          el('button', { type: 'button', class: 'button', onClick: fetchActivity }, t('Retry loading activity')));
      } else setMessage(feedback, error.message);
    } finally { checking = false; }
  }

  cancel.addEventListener('click', async () => {
    if (cancellation || run?.status !== 'running') return;
    const runId = run.runId;
    cancellation = true;
    message.focus();
    displayRun(run);
    try {
      const response = await api('/api/runs/current?' + new URLSearchParams({ runId }), { method: 'DELETE' });
      if (response || run?.runId !== runId || run.status !== 'running') return;
      cancellation = false;
      renderEmpty(t('This audit has ended'), t('No audit is running.'), buttonLink(t('View reports'), '/history'));
      await fetchActivity();
    } catch (error) {
      if (run?.runId !== runId || run.status !== 'running') return;
      if (error.code === 'run-changed') {
        if (byId) renderEmpty(t('This audit has ended'), error.message, buttonLink(t('View current audit'), '/activity', true));
        else {
          displayRun(run);
          setMessage(feedback, error.message);
          await fetchActivity();
        }
        return;
      }
      cancellation = false;
      displayRun(run);
      setMessage(feedback, error.message);
      feedback.focus();
    }
  });

  if (requestedId && !byId) {
    renderEmpty(t('Invalid audit link'), t('Open Activity to see the current or most recent audit.'));
    return;
  }
  subscribeRun(consume);
  window.addEventListener('pagehide', () => {
    clearInterval(elapsedTimer);
    elapsedTimer = undefined;
  });
  window.addEventListener('pageshow', () => {
    if (run?.status === 'running' && elapsedTimer === undefined) displayRun(run);
  });
  fetchActivity();
}
