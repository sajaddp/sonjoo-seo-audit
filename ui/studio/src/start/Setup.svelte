<script>
  import { onMount, tick, untrack } from 'svelte';
  import { startAudit } from '../Confirm.svelte';
  import { api, getInfo } from '../../../workbench/core.js';
  import { announceRun, subscribeRun } from '../../../workbench/live.js';
  import { loadCrawlProfiles, normalizeWebsiteAddress, profileHref, profileLabel, profileRendering, profileScope } from '../../../workbench/profiles.js';
  import { t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';
  import GoogleOptions from '../integrations/GoogleOptions.svelte';
  import CrawlReview from '../explorer/CrawlReview.svelte';
  import AuditMode from './AuditMode.svelte';
  import SettingsSearch from './SettingsSearch.svelte';
  import MobileBudget from './MobileBudget.svelte';
  import Configuration from './Configuration.svelte';

  let { url, welcome = false } = $props();
  const query = untrack(() => url.searchParams);
  const MAX_BODY_BYTES = 2 * 1024 * 1024;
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

  const replayId = query.get('resumeRun');
  const listSource = query.get('fromList');
  const sourceAuditId = query.get('fromAudit');
  const restoreAudit = runIdPattern.test(sourceAuditId ?? '');
  const restoreRun = runIdPattern.test(replayId ?? '');
  const restoreList = listSourcePattern.test(listSource ?? '');
  const requestedMode = query.get('mode');
  const requestedProfile = query.get('profileId');
  const initialMode = restoreList ? 'list' : modes.some(([id]) => id === requestedMode) ? requestedMode
    : query.get('crawl') === 'false' ? 'single' : 'crawl';
  let mode = $state(initialMode);
  let address = $state(query.get('url') ?? '');
  let capabilities = $state.raw(null);
  let defaults = $state.raw(null);
  let findingInfo = $state(true);
  let restoring = $state(restoreList || restoreRun || restoreAudit);
  let activeRun = $state.raw(null);
  let starting = $state(false);
  let selectedProfile = $state.raw(null);
  let frozenProfile = $state.raw(null);
  let profileRows = $state.raw([]);
  let profileOrigin = $state();
  let profileTimer;
  let profileSerial = 0;
  let profileLoading = $state(false);
  let profileFailed = $state(false);
  let profileStatus = $state('');
  let profileRetry = $state(false);
  let settingsError = $state('');
  let restoreError = $state('');
  let error = $state('');
  let invalidInput;
  let importing = $state.raw(null);
  let form, submit, fieldError, google;
  let review = $state();
  let configuration = $state();
  let searchSummary = $state(t('Off'));
  const manual = new Set();
  const fields = $state({
    maxPages: query.get('maxPages') ?? '', concurrency: query.get('concurrency') ?? 3, timeout: query.get('timeout') ?? 30000,
    maxDuration: query.get('maxDuration') ?? '', maxDepth: query.get('maxDepth') ?? '', question: query.get('question') ?? '',
    mobile: query.get('mobile') === 'true', simulateInteraction: query.get('simulateInteraction') === 'true',
    discoverSitemaps: query.get('discoverSitemaps') === 'true', save: query.get('save') !== 'false',
    measureCwv: query.get('render') === 'true', recordText: false, capture: false, warc: false,
    signIn: false, approve: false, marker: '', urlList: '', storage: 32,
    all: query.get('mobileBudget') === 'all', count: query.get('mobileBudget') === 'all' ? 25 : query.get('mobileBudget') ?? 25,
  });
  let files = $state.raw();
  let customMemory = $state(false);
  // Preserve the typed decimal, even when valueAsNumber rounds it up to 2.5.
  let memoryText = $state('2.5');
  let memoryOpen = $state(false);
  let networkOpen = $state(['timeout', 'concurrency', 'maxDuration', 'maxDepth'].some(key => query.has(key)));
  let questionOpen = $state(!!query.get('question'));
  let optionsOpen = $state(!!query.get('question') || ['timeout','concurrency','maxDuration','maxDepth'].some(key => query.has(key))
    || query.get('mobile') === 'true' || query.get('simulateInteraction') === 'true');

  const listing = $derived(mode === 'list');
  const crawling = $derived(mode !== 'single');
  const linked = $derived(mode === 'crawl');
  const upload = $derived(listing && files?.[0]);
  const privateRun = $derived(linked && fields.signIn);
  const missingBrowser = $derived(capabilities?.browserRender === false);
  const rendering = $derived(!privateRun && !missingBrowser && !!defaults && fields.measureCwv);
  const mobile = $derived(capabilities?.mobileParity === true);
  const interaction = $derived(!crawling && capabilities?.simulateInteraction === true);
  const mobileBudget = $derived(crawling && rendering && mobile && fields.mobile);
  const evidence = $derived(crawling && !privateRun && fields.capture);
  const website = $derived(normalizeWebsiteAddress(address));
  const destination = $derived(listing ? '' : website);
  const origin = $derived(destination ? new URL(destination).origin : '');
  const disabled = $derived(starting || restoring || profileLoading || profileFailed || !!activeRun || findingInfo || !defaults);
  const hasProfiles = $derived(profileRows.length > 0 || frozenProfile?.origin === profileOrigin);
  const profileValue = $derived(selectedProfile?.sourceAuditId ? 'recorded' : selectedProfile ? String(selectedProfile.id) : '');
  const reviewSummary = $derived(review?.showSummary());
  const categoryCount = $derived(configuration?.categories().length ?? 0);
  const extractionCount = $derived(selectedProfile?.config?.custom?.extract?.length ?? 0);
  const collection = $derived(privateRun ? t('Private · browser sign-in') : rendering ? t('Chromium rendering') : t('HTTP responses'));
  const kept = $derived([!privateRun && fields.recordText && t('Page text'), evidence && t('Private captures'), evidence && fields.warc && 'WARC'].filter(Boolean));
  const scopeSummary = $derived.by(() => {
    if (listing) {
      if (upload) return t('URLs from CSV');
      const count = fields.urlList.split(/\r?\n/).filter(line => line.trim()).length;
      return count ? t(count === 1 ? '{count} URL entry' : '{count} URL entries', { count }) : t('URL list');
    }
    if (!crawling) return t('One page');
    let text = t(Number(fields.maxPages) === 1 ? 'Up to 1 page' : 'Up to {count} pages', { count: fields.maxPages || '—' });
    if (linked && fields.maxDepth != null && fields.maxDepth !== '') text += Number(fields.maxDepth) === 0
      ? t(', starting URLs only') : t(', crawl depth limit {depth}', { depth: fields.maxDepth });
    return text;
  });

  function readableUrl(value) {
    if (/%[89a-f]/i.test(value)) {
      try {
        const readable = decodeURI(value);
        if (!/[\p{Cc}\p{Bidi_Control}]/u.test(readable)) return readable;
      } catch { /* Keep the original URL when an escape is incomplete. */ }
    }
    return value;
  }

  function restoreMemory(gib) {
    customMemory = Number.isFinite(gib) && gib >= 2.5;
    memoryText = customMemory ? String(gib) : '2.5';
    if (customMemory) memoryOpen = optionsOpen = true;
  }

  const requestOverrides = new Map([
    ['maxPages', 'maxPages'], ['concurrency', 'concurrency'], ['timeout', 'timeout'], ['maxDuration', 'maxDuration'], ['maxDepth', 'maxDepth'],
    ['question', 'question'], ['save', 'save'], ['render', 'measureCwv'], ['discoverSitemaps', 'discoverSitemaps'],
    ['mobile', 'mobile'], ['mobileBudget', 'mobileBudget'], ['simulateInteraction', 'simulateInteraction'], ['mode', 'mode'], ['crawl', 'mode'],
  ]);
  if (!restoreAudit) {
    for (const [parameter, key] of requestOverrides) if (query.has(parameter)) manual.add(key);
  }
  if (initialMode === 'list' && query.get('fromLogs') === '1') {
    fields.urlList = sessionStorage.getItem('logAuditUrls') ?? '';
    sessionStorage.removeItem('logAuditUrls');
    manual.add('urlList');
  }

  function applyProfile(profile, reset = false) {
    if (reset) {
      manual.clear();
      files = new DataTransfer().files;
    }
    if (profile?.sourceAuditId || selectedProfile?.sourceAuditId) {
      restoreMemory(profile?.config?.crawler?.memory_budget_bytes / 2 ** 30);
    }
    if (profile !== selectedProfile) {
      review.invalidate();
      fields.approve = false;
    }
    selectedProfile = profile;
    const values = profile?.options ?? {};
    if (!manual.has('mode')) mode = values.sitemapOnly ? 'sitemap' : profile ? profileScope(values) : initialMode;
    const next = {
      maxPages: values.maxPages ?? defaults?.maxPages ?? '', concurrency: values.concurrency ?? 3,
      timeout: values.timeout ?? 30000, maxDuration: values.maxDuration ?? '', question: values.question ?? '',
      urlList: values.urlList ?? '', recordText: !!profile?.config?.crawler?.record_text,
      maxDepth: (Object.hasOwn(values, 'maxDepth') ? values.maxDepth : profile?.config?.crawler?.max_depth) ?? '',
      discoverSitemaps: values.discoverSitemaps ?? defaults?.discoverSitemaps ?? false, mobile: values.mobile ?? false,
      simulateInteraction: values.simulateInteraction ?? false, save: values.save ?? true,
      measureCwv: profileRendering(values, defaults?.measureCwv),
    };
    for (const [key, value] of Object.entries(next)) if (!manual.has(key)) fields[key] = value;
    if (!manual.has('mobileBudget')) {
      fields.all = values.mobileBudget === 'all';
      fields.count = fields.all ? 25 : values.mobileBudget ?? 25;
    }
    if (fields.maxDepth != null && fields.maxDepth !== '') optionsOpen = networkOpen = true;
  }

  function chooseProfile(event) {
    profileFailed = profileRetry = false;
    profileStatus = '';
    const id = event.currentTarget.value;
    applyProfile(id === 'recorded' ? frozenProfile : profileRows.find(profile => String(profile.id) === id), true);
  }

  function loadProfiles(immediate = false) {
    if (restoreRun || restoreList && !restoreAudit) return;
    const target = website;
    const origin = target && new URL(target).origin;
    if (profileOrigin === origin) return;
    profileOrigin = origin;
    const token = ++profileSerial;
    clearTimeout(profileTimer);
    profileRows = [];
    profileLoading = Boolean(origin);
    profileFailed = profileRetry = false;
    profileStatus = origin ? t('Checking for saved crawl profiles…') : '';
    if (selectedProfile && selectedProfile.origin !== origin) applyProfile();
    if (!origin) return;
    const load = async () => {
      try {
        const found = await loadCrawlProfiles(target);
        if (token !== profileSerial) return;
        profileRows = found;
        const requested = requestedProfile && normalizeWebsiteAddress(query.get('url') ?? '');
        const explicit = requested && new URL(requested).origin === origin;
        const picked = selectedProfile?.sourceAuditId ? selectedProfile
          : explicit ? found.find(profile => String(profile.id) === requestedProfile)
            : found.find(({ isDefault }) => isDefault);
        profileStatus = explicit && !picked
          ? t('The requested profile is unavailable. Select another profile or run with application defaults.')
          : !picked && found.length ? t('This site has no default profile.') : '';
        applyProfile(picked);
      } catch {
        if (token !== profileSerial) return;
        profileFailed = !selectedProfile?.sourceAuditId;
        profileRetry = true;
        profileStatus = t('Crawl profiles could not be loaded. Change the website URL or retry.');
      } finally {
        if (token === profileSerial) profileLoading = false;
      }
    };
    if (immediate) load();
    else profileTimer = setTimeout(load, 220);
  }

  function step(direction) {
    const limit = form.elements['audit-page-limit'];
    if (direction === -1 && limit.valueAsNumber <= 1 || direction === 1 && limit.valueAsNumber >= Number.MAX_SAFE_INTEGER) return;
    limit.stepUp(direction);
    limit.dispatchEvent(new Event('input', { bubbles: true }));
  }

  function edit(event) {
    const control = event.target;
    if (error) {
      // Changing an unrelated option doesn't correct an invalid destination or page limit.
      const scope = control.name === 'audit-mode' ? control.value : mode;
      const addressError = invalidInput?.id === 'audit-address' && scope !== 'list' && (!website || website.length > 2048);
      const limitError = invalidInput?.id === 'audit-page-limit' && (scope === 'crawl' || scope === 'sitemap')
        && (!invalidInput.value || !invalidInput.validity.valid);
      if (!addressError && !limitError) showError('');
    }
    if (control.name) manual.add(control.name === 'audit-mode' ? 'mode' : control.name);
    if (control !== review.approve()) review.invalidate();
    if (control.id !== 'approve-sign-in') fields.approve = false;
    if (control.id === 'audit-address') loadProfiles();
  }

  async function showError(message, input) {
    if (invalidInput) {
      invalidInput.removeAttribute('aria-invalid');
      const descriptions = (invalidInput.getAttribute('aria-describedby') ?? '').split(/\s+/).filter(id => id && id !== fieldError.id);
      if (descriptions.length) invalidInput.setAttribute('aria-describedby', descriptions.join(' '));
      else invalidInput.removeAttribute('aria-describedby');
    }
    invalidInput = input;
    error = message;
    if (!message) { submit.before(fieldError); return; }
    const adjacent = input?.closest('.run-field, .run-toggle, .run-google');
    if (input?.id === 'audit-memory') adjacent.after(fieldError);
    else (adjacent ?? submit).before(fieldError);
    for (let section = input?.closest('details'); section; section = section.parentElement.closest('details')) section.open = true;
    if (input) {
      input.setAttribute('aria-invalid', 'true');
      input.setAttribute('aria-describedby', [input.getAttribute('aria-describedby'), fieldError.id].filter(Boolean).join(' '));
    }
    await tick();
    (input ?? fieldError)?.focus();
  }

  function memoryIssue() {
    const gib = Number(memoryText);
    const roundedUp = gib === 2.5 && memoryText.replace('.', '').replace(/^0+/, '').startsWith('24');
    if (!Number.isFinite(gib) || gib < 2.5 || roundedUp) return t('Enter at least 2.5 GiB or choose Automatic.');
    if (gib >= 2 ** 34) return t('This memory limit is too large. Enter a smaller value in GiB.');
    return null;
  }

  function fieldIssue(field, name, required) {
    if (!required && field.value === '' && !field.validity.badInput) return null;
    const value = field.valueAsNumber;
    if (Number.isInteger(value) && value >= Number(field.min) && value <= Number(field.max)) return null;
    if (field.id === 'audit-page-limit') {
      return t(value > Number.MAX_SAFE_INTEGER ? 'Page limit is too large. Enter a smaller number.' : 'Enter a whole number of pages, at least 1.');
    }
    return t('{name} must be a whole number between {min} and {max}.', { name, min: field.min, max: field.max });
  }

  async function submitAudit(event) {
    event.preventDefault();
    if (disabled) return;
    showError('');
    const byId = id => form.elements[id];
    const marker = byId('signed-in-element');
    const targetUrl = byId('audit-address');
    const file = byId('audit-csv');
    const textarea = byId('audit-urls');
    const memory = byId('audit-memory');
    const timeout = byId('audit-timeout');
    const maxPages = byId('audit-page-limit');
    const maxDepth = byId('audit-max-depth');
    const maxDuration = byId('audit-duration');
    const concurrency = byId('audit-concurrency');
    const storage = byId('capture-mib');
    const budget = byId('mobile-budget-count');
    if (privateRun && (!/^[.#][a-zA-Z_][a-zA-Z0-9_-]{0,79}$/.test(marker.value.trim()) || !fields.approve)) {
      optionsOpen = true;
      showError(t('Enter an #id or .class and authorize this private crawl.'), marker);
      return;
    }
    const listMode = mode === 'list';
    const signedIn = privateRun;
    const csv = upload;
    const normalized = destination;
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
    if (!budget.disabled) numericInputs.push([budget, t('Mobile attempts'), true]);
    if (!privateRun && mode !== 'single' && fields.capture) {
      if (!fields.save) {
        showError(t('Save this report to keep private captures, or turn off Keep private page evidence in Checks and collection.'), byId('audit-save'));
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
    if (customMemory && memoryIssue()) {
      showError(memoryIssue(), memory);
      return;
    }
    starting = true;
    const measureCwv = rendering;
    const settings = { crawl: mode !== 'single', measureCwv, save: fields.save,
      timeout: timeout.valueAsNumber || 30000 };
    if (customMemory) settings.memoryGiB = memory.valueAsNumber;
    else if (selectedProfile?.sourceAuditId) settings.memoryGiB = null;
    if (selectedProfile?.sourceAuditId) settings.sourceAuditId = selectedProfile.sourceAuditId;
    else if (selectedProfile) settings.profileId = selectedProfile.id;
    else settings.useSiteProfile = false;
    if (fields.question.trim()) settings.question = fields.question.trim();
    else if (selectedProfile?.options.question) settings.question = null;
    if (mode !== 'list' && selectedProfile?.options.urlList) settings.urlList = null;
    if (mode === 'sitemap') {
      settings.sitemapOnly = true;
      settings.maxPages = maxPages.valueAsNumber;
    }
    if (mode === 'crawl') {
      settings.maxPages = maxPages.valueAsNumber;
      settings.discoverSitemaps = fields.discoverSitemaps;
      if (maxDepth.value !== '') settings.maxDepth = maxDepth.valueAsNumber;
      else if (manual.has('maxDepth') || selectedProfile?.options.maxDepth != null) settings.maxDepth = null;
    }
    if (settings.crawl) {
      settings.concurrency = concurrency.valueAsNumber || 3;
      if (maxDuration.value) settings.maxDuration = maxDuration.valueAsNumber;
      else if (selectedProfile?.options.maxDuration) settings.maxDuration = null;
      if (!privateRun && fields.capture) {
        settings.captureMiB = storage.valueAsNumber;
        settings.warc = fields.warc;
      }
    }
    if (measureCwv) {
      if (mobile) settings.mobile = fields.mobile;
      if (mobileBudget) settings.mobileBudget = fields.all ? 'all' : budget.valueAsNumber;
      if (interaction) settings.simulateInteraction = fields.simulateInteraction;
    }
    const configPatch = configuration.changed();
    const keepText = settings.crawl && !privateRun && fields.recordText;
    if (keepText || selectedProfile?.config?.crawler?.record_text) (configPatch.crawler ??= {}).record_text = Boolean(keepText);
    if (Object.keys(configPatch).length) settings.config = configPatch;
    const categories = configuration.categories();
    if (categories.length || selectedProfile?.options.categories?.length) settings.categories = categories;
    try {
      if (listMode) {
        settings.urlList = csv ? await csv.text() : textarea.value;
        settings.listFormat = csv ? 'csv' : 'text';
      } else settings.url = normalized;
      try { settings.auditReview = review.input(normalized); }
      catch (error) { optionsOpen = true; showError(error.message, review.approve()); return; }
      if (signedIn) {
        settings.browserSignIn = { origin: new URL(normalized).origin, authorized: true, marker: marker.value.trim() };
        settings.concurrency = 1;
        settings.discoverSitemaps = false;
        fields.approve = false;
      }
      try { if (!signedIn) settings.searchConsole = await google.input(); }
      catch (error) { showError(error.message, google.field()); return; }
      const body = JSON.stringify(settings);
      if (new TextEncoder().encode(body).length > MAX_BODY_BYTES) {
        showError(t('Use smaller files. The request must fit within 2 MiB.'), settings.searchConsole ? google.field() : upload ? file : textarea);
        return;
      }
      const controller = new AbortController();
      if (settings.searchConsole?.method === 'google') importing = controller;
      const started = await startAudit(body, '/api/runs', controller.signal);
      if (!started) {
        tick().then(() => submit?.focus());
        return;
      }
      const { runId, run } = started;
      if (run) announceRun(run);
      location.assign(activityHref(runId, true));
    } catch (failure) {
      if (failure.name === 'AbortError') {
        showError(t('Cancelled'), google.field());
        return;
      }
      if (failure.code === 'search-console') {
        if (failure.status === 401) google.refresh();
        showError(failure.message, google.field());
        return;
      }
      if (failure.status === 409 && failure.details?.currentRun?.runId) {
        showError(t('An audit is already running. View it in Activity before starting another audit.'));
        activeRun = failure.details.currentRun;
        return;
      }
      if (failure.details?.option === 'memoryGiB') {
        starting = false;
        showError(t('Enter a supported limit of at least 2.5 GiB or choose Automatic.'), memory);
        return;
      }
      const invalid = failure.details?.invalidRows ?? [];
      const samples = invalid.slice(0, 3).map((row) => `Row ${row.row}: ${row.reason ?? row.value}`).join(' ');
      showError([failure.message, samples].filter(Boolean).join(' '), invalid.length ? (upload ? file : textarea) : null);
    } finally {
      importing = null;
      starting = false;
    }
  }

  function fillFromRun(run) {
    const args = run.args ?? {};
    mode = args.sitemapOnly ? 'sitemap' : args.seedUrls?.length ? 'list' : args.crawl ? 'crawl' : 'single';
    address = args.url ?? run.url ?? '';
    Object.assign(fields, {
      urlList: args.seedUrls?.join('\n') ?? '', maxPages: args.maxPages ?? defaults?.maxPages ?? '',
      concurrency: args.concurrency ?? 3, timeout: args.timeout ?? 30000,
      maxDuration: args.maxDuration ?? '', maxDepth: args.maxDepth ?? '', question: args.question ?? '',
      mobile: args.mobile === true, simulateInteraction: args.simulateInteraction === true,
      all: args.mobileBudget === 'all', count: args.mobileBudget === 'all' ? 25 : args.mobileBudget ?? 25,
      save: args.save !== false, measureCwv: args.measureCwv === true, discoverSitemaps: args.discoverSitemaps === true,
    });
    restoreMemory(args.memoryGiB);
    if (fields.maxDepth !== '') optionsOpen = networkOpen = true;
    questionOpen = Boolean(fields.question);
  }

  async function checkBrowser(event) {
    if (findingInfo) return;
    const button = event.currentTarget;
    const focused = document.activeElement === button;
    await loadOptions(true);
    await tick();
    if (focused && document.activeElement === document.body) {
      (missingBrowser ? button : form?.querySelector('#audit-render'))?.focus();
    }
  }

  async function loadOptions(refresh = false) {
    findingInfo = true;
    try {
      const info = await getInfo(refresh);
      capabilities = info.capabilities ?? {};
      defaults = info.auditDefaults;
      if (!restoreRun && !restoreAudit) {
        const values = selectedProfile?.options ?? {};
        if (!manual.has('maxPages')) fields.maxPages = values.maxPages ?? defaults.maxPages;
        if (!manual.has('discoverSitemaps')) fields.discoverSitemaps = values.discoverSitemaps ?? defaults.discoverSitemaps;
        if (!manual.has('measureCwv')) fields.measureCwv = profileRendering(values, defaults.measureCwv);
      }
      settingsError = '';
    } catch {
      settingsError = t('Audit defaults could not be loaded.');
    } finally { findingInfo = false; }
  }

  async function restore() {
    try {
      if (restoreAudit) {
        const { audit, result } = await api('/api/audits/' + encodeURIComponent(sourceAuditId));
        const settings = audit?.run?.effectiveOptions;
        if (!settings) throw new Error(t('This audit does not contain recorded settings.'));
        address = settings.url ?? audit.startUrl ?? result.url;
        const options = { ...settings, measureCwv: settings.measureCwv ?? false,
          discoverSitemaps: settings.discoverSitemaps ?? result?.run?.discoverSitemaps
            ?? audit.run.effectiveConfig?.crawler?.discover_sitemaps ?? false,
          urlList: settings.seedUrls?.length ? settings.seedUrls.join('\n') : settings.urlList };
        frozenProfile = { sourceAuditId, origin: new URL(address).origin, name: 'Recorded audit settings', options,
          config: audit.run.effectiveConfig };
        applyProfile(frozenProfile);
      } else if (restoreRun) {
        fillFromRun(await api('/api/runs/' + encodeURIComponent(replayId)));
      } else {
        const { scope } = await api(listSource + '/crawl?limit=1');
        if (!Array.isArray(scope?.seeds)) throw new Error(t('The previous URL list could not be restored.'));
        fields.urlList = scope.seeds.join('\n');
      }
    } catch {
      restoreError = t('The previous scope could not be restored. Enter the target again.');
    } finally {
      restoring = false;
      loadOptions();
      if (restoreAudit) loadProfiles(true);
    }
  }

  onMount(() => {
    const unsubscribe = subscribeRun(run => activeRun = run?.status === 'running' ? run : null);
    if (restoring) restore();
    else {
      loadOptions();
      loadProfiles(true);
    }
    return () => {
      clearTimeout(profileTimer);
      profileSerial++;
      unsubscribe();
    };
  });
</script>

{#snippet toggle(key, id, label, note, hidden = false, disabled = false)}
  <label class="run-toggle" {hidden}>
    <input type="checkbox" {id} name={key} aria-label={t(label)} aria-describedby={id + '-hint'} {disabled} bind:checked={fields[key]} />
    <span><strong>{t(label)}</strong><small id={id + '-hint'}>{t(note)}</small></span>
  </label>
{/snippet}
{#snippet numberField(key, id, label, min, max, hint = '', hidden = false)}
  <label class="field run-field" {hidden}>
    <span class="label">{t(label)}</span>
    <input type="number" {id} name={key} aria-label={t(label)} aria-describedby={hint ? id + '-hint' : undefined}
      {min} {max} step="1" inputmode="numeric" disabled={hidden} bind:value={fields[key]} />
    {#if hint}<span class="run-hint" id={id + '-hint'}>{t(hint)}</span>{/if}
  </label>
{/snippet}

<header class="page-header">
  <div class="page-heading">
    <h1 class="text-balance">{t(welcome ? 'What would you like to audit?' : 'New audit')}</h1>
    <p class="page-description">{t('Only audit sites you have permission to check.')}</p>
  </div>
</header>
{#if activeRun}
  <div class="run-feedback run-notice" role="status">
    <p>{t('Audit running on')} <bdi>{activeRun.url ?? t('the current target')}</bdi>.</p>
    <a class="button" href={activityHref(activeRun.runId)}>{t('View activity')}</a>
  </div>
{/if}
{#if settingsError}
  <div class="run-feedback run-notice" role="status">
    <p>{settingsError}</p>
    <button type="button" class="button" disabled={findingInfo} onclick={() => loadOptions(true)}>{t('Retry loading settings')}</button>
  </div>
{/if}
{#if restoreError}<div class="run-feedback run-notice" role="status"><p>{restoreError}</p></div>{/if}

<form class="run-setup" id="audit-setup" bind:this={form} novalidate oninput={edit} onsubmit={submitAudit}>
  <div class="run-editor">
    <section class="run-target" aria-labelledby="audit-target-title">
      <h2 id="audit-target-title">{t('Audit scope')}</h2>
      <AuditMode {modes} bind:selected={mode} />
      <div class="run-destination">
        <label class="field run-field" hidden={listing && !profileOrigin}>
          <span class="label">{t('Website URL')}</span>
          <input id="audit-address" type="text" inputmode="url" autocomplete="url" autocapitalize="none" spellcheck="false"
            placeholder={restoreList || (restoreRun && !query.get('url')) ? 'https://example.com' : 'example.com'}
            maxlength="2048" aria-label={t('Website URL')} aria-describedby="audit-address-hint"
            disabled={(listing && !profileOrigin) || restoring} bind:value={address} />
          <span class="run-hint" id="audit-address-hint">{t(mode === 'sitemap'
            ? 'Enter the full URL of one XML sitemap or sitemap index. Links on listed pages do not expand the crawl.'
            : mode === 'single' ? 'Enter the exact page you want to check.' : 'A domain or a full page URL.')}</span>
        </label>
        <div class="field run-field" hidden={!crawling || listing}>
          <label for="audit-page-limit" class="label">{t('Page limit')}</label>
          <div class="run-limit-control">
            <button type="button" class="button" aria-label={t('Decrease page limit')} aria-disabled={fields.maxPages <= 1} onclick={() => step(-1)}>−</button>
            <input id="audit-page-limit" name="maxPages" type="number" min="1" max={Number.MAX_SAFE_INTEGER} step="1" inputmode="numeric"
              aria-describedby="audit-page-limit-hint" bind:value={fields.maxPages} />
            <button type="button" class="button" aria-label={t('Increase page limit')} aria-disabled={fields.maxPages >= Number.MAX_SAFE_INTEGER} onclick={() => step(1)}>+</button>
          </div>
          <span class="run-hint" id="audit-page-limit-hint">{t(!selectedProfile && defaults && Number(fields.maxPages) === defaults.maxPages
            ? 'You can raise this default for free.' : 'Maximum pages to collect.')}</span>
        </div>
      </div>
      <div class="run-list-fields" hidden={!listing}>
        <label class="field run-field">
          <span class="label">{t('URLs, one per line')}</span>
          <textarea id="audit-urls" name="urlList" rows="5" spellcheck="false" aria-label={t('URLs, one per line')}
            aria-describedby="audit-urls-hint" placeholder={'https://example.com/about\nhttps://example.com/pricing'}
            disabled={!listing || !!upload || restoring} bind:value={fields.urlList}></textarea>
          <span class="run-hint" id="audit-urls-hint">{t('Use full HTTP or HTTPS addresses. The result records invalid rows.')}</span>
        </label>
        <div class="run-file-row">
          <label class="field run-field">
            <span class="label">{t('Upload CSV')}</span>
            <input id="audit-csv" name="urlList" type="file" accept=".csv,text/csv" aria-label={t('Upload CSV')}
              aria-describedby="audit-csv-hint" disabled={!listing || restoring} bind:files />
            <span class="run-hint" id="audit-csv-hint">{t('A column named URL can be used alongside other columns.')}</span>
          </label>
          <button type="button" class="button run-clear-file" hidden={!upload}
            onclick={() => { files = new DataTransfer().files; manual.add('urlList'); tick().then(() => form.elements['audit-urls'].focus()); }}>{t('Remove CSV')}</button>
        </div>
      </div>
      <a class="run-jump" href="#audit-review-title">{t('Review and run')}<Icon name="arrow" size={16} /></a>
      <div class="run-profile-controls" hidden={!profileOrigin}>
        <label class="field run-field" hidden={!hasProfiles}>
          <span class="label">{t('Crawl profile')}</span>
          <select id="audit-profile" aria-label={t('Crawl profile')} value={profileValue} disabled={profileLoading} onchange={chooseProfile}>
            <option value="">{t('Application defaults')}</option>
            {#if frozenProfile && frozenProfile.origin === profileOrigin}<option value="recorded">{frozenProfile.name}</option>{/if}
            {#each profileRows as item (item.id)}<option value={String(item.id)}>{profileLabel(item)}</option>{/each}
          </select>
        </label>
        <a href={profileHref(website)}>{t('Manage profiles for this site')}</a>
        <p class="run-hint" hidden={!hasProfiles}>{t('Changes to these settings apply only to this audit.')}</p>
        <p class="run-hint profile-status" role="status" hidden={!profileStatus}>{profileStatus}
          {#if profileRetry}
            <button type="button" class="button lib-small-button" onclick={() => { profileOrigin = undefined; loadProfiles(true); }}>{t('Retry profiles')}</button>
          {/if}
        </p>
      </div>
      <div class="run-browser" hidden={privateRun}>
        {#if missingBrowser}
          <p class="run-hint" role="status">{t(findingInfo ? 'Checking for a browser…' : 'No compatible browser found. This audit will skip JavaScript and speed checks.')}</p>
          {#if capabilities.chromiumOnly}
            <p class="run-hint">{t('Install Chromium from your Linux software manager.')}</p>
          {/if}
          <div class="row text-sm">
            {#if !capabilities.chromiumOnly}
              <a href="https://www.google.com/chrome/" target="_blank" rel="noopener noreferrer" aria-label={t('Download Google Chrome')}><Icon name="download" size={15}/><bdi>Chrome</bdi></a>
              <a href="https://www.microsoft.com/edge/download" target="_blank" rel="noopener noreferrer" aria-label={t('Download Microsoft Edge')}><Icon name="download" size={15}/><bdi>Edge</bdi></a>
            {/if}
            <button type="button" class="button lib-small-button" disabled={findingInfo} onclick={checkBrowser}>{t('Check again')}</button>
          </div>
        {:else}
          {@render toggle('measureCwv', 'audit-render', 'Render with Chromium', linked
            ? 'Follow JavaScript links and measure browser performance.' : 'Include JavaScript content and browser measurements.', privateRun, !defaults)}
          {#if !defaults}<p class="run-hint" role="status">{t(findingInfo ? 'Checking for a browser…' : 'Chromium availability could not be determined.')}</p>{/if}
        {/if}
      </div>
      <div class="run-browser" hidden={privateRun || !crawling}>
        {@render toggle('recordText', 'audit-text', 'Save text for content analysis',
          'For AI review and comparisons. Save only authorized, non-sensitive text on this device.')}
        <a class="run-hint" href="/settings#ai" target="_blank" rel="noopener">{t('Set up AI')}</a>
      </div>
      <fieldset id="audit-google" tabindex="-1" class="run-google stack" hidden={privateRun}>
        <GoogleOptions bind:this={google} describe={label => searchSummary = label} />
      </fieldset>
    </section>
    <details class="run-options run-disclosure" bind:open={optionsOpen}>
      <summary title={t('Rendering, evidence, crawl limits and rules')}><span>{t('Checks and collection')}</span></summary>
      <SettingsSearch />
      <div class="run-browser-options" hidden={!rendering || (!mobile && !interaction)}>
        {@render toggle('mobile', 'audit-mobile', 'Mobile parity', 'Render pages again on mobile. This takes extra time. Failed attempts count toward the limit.', !mobile)}
        <MobileBudget visible={mobileBudget} bind:all={fields.all} bind:count={fields.count} />
        {@render toggle('simulateInteraction', 'audit-interaction', 'Simulate interaction', 'Collect interaction measurements for this page.', !interaction)}
      </div>
      <div class="run-evidence">
        {@render toggle('discoverSitemaps', 'audit-discover-sitemaps', 'Discover URLs from XML sitemaps',
          'Include eligible URLs listed in the site’s sitemaps.', privateRun || !linked, !linked)}
        {@render toggle('capture', 'audit-capture', 'Keep private page evidence',
          'Only for authorized public URLs. HTML, rendered DOM and screenshots may contain secrets. Stored locally until deleted. Requires a saved crawl.', privateRun || !crawling)}
        <label hidden={!evidence}>{t('Evidence budget (MiB)')}<input id="capture-mib" type="number" min="1" max="256" step="1" inputmode="numeric" bind:value={fields.storage} /></label>
        {@render toggle('warc', 'audit-warc', 'Include HTTP responses for WARC export',
          'Saves same-origin GET responses, redirects and rendered resources within the same budget. Treat archives as sensitive.', !evidence)}
      </div>
      <div class="run-browser" hidden={!linked}>
        {@render toggle('signIn', 'audit-sign-in', 'Sign in for this crawl', 'Only for sites you are authorized to access. Uses a new Chromium window for one origin.', false, missingBrowser)}
        <div class="stack" hidden={!privateRun}>
          <label class="field run-field">
            <span class="label">{t('Signed-in element')}</span>
            <input id="signed-in-element" placeholder="#account-menu" maxlength="81" dir="ltr" aria-label={t('Signed-in element')}
              aria-describedby="signed-in-element-hint" bind:value={fields.marker} />
            <span class="run-hint" id="signed-in-element-hint">{t('Enter an #id or .class in the HTML of every private page and absent from the login form.')}</span>
          </label>
          <small class="run-hint">{t('Requires local Playwright. One worker, no rendering, redirects or archives. Reports may contain private content.')}</small>
          <label class="run-toggle">
            <input type="checkbox" id="approve-sign-in" aria-label={t('I authorize access for this run')} bind:checked={fields.approve} />
            <span><strong>{t('I authorize access for this run')} · <bdi dir="ltr">{origin}</bdi></strong></span>
          </label>
        </div>
      </div>
      <CrawlReview bind:this={review} hidden={privateRun || !linked || !fields.recordText} />
      <details class="run-disclosure" bind:open={questionOpen}>
        <summary><span>{t('Local answer check')}</span></summary>
        <div class="run-disclosure-body">
          <label class="field run-field">
            <span class="label">{t('Question')}</span>
            <input id="audit-question" name="question" type="text" maxlength="500" placeholder={t('What is the return policy?')}
              aria-label={t('Question')} aria-describedby="audit-question-hint" bind:value={fields.question} />
            <span class="run-hint" id="audit-question-hint">{t('Find supporting text in the entry page using local matching.')}</span>
          </label>
        </div>
      </details>
      <details class="run-disclosure" bind:open={networkOpen}>
        <summary><span>{t('Fetch and crawl settings')}</span></summary>
        <div class="run-disclosure-body">
          <div class="stack">
            {@render numberField('timeout', 'audit-timeout', 'Request timeout (milliseconds)', 1000, 120000)}
            <div class="run-crawl-fields" hidden={!crawling}>
              {@render numberField('concurrency', 'audit-concurrency', 'Concurrent requests', 1, 20, '', privateRun)}
              {@render numberField('maxDuration', 'audit-duration', 'Crawl time limit (seconds)', 10, 3600, 'Optional. Leave blank for the configured default.')}
              {@render numberField('maxDepth', 'audit-max-depth', 'Crawl depth limit', 0, 10000,
                '0 collects only starting URLs. Sitemaps can supply more starting URLs. Clear a shown limit to remove it for this audit.', !linked)}
            </div>
          </div>
        </div>
      </details>
      <details class="run-disclosure" bind:open={memoryOpen}>
        <summary><span>{t('Advanced settings')}</span></summary>
        <div class="run-disclosure-body">
          <div class="run-memory">
            <label class="field run-field"><span class="label">{t('Sonjoo memory')}</span>
              <select id="audit-memory-mode" aria-describedby="audit-memory-hint" aria-label={t('Sonjoo memory')}
                disabled={restoring || starting} value={customMemory ? 'custom' : 'auto'} onchange={event => customMemory = event.currentTarget.value === 'custom'}>
                <option value="auto">{t('Automatic')}</option><option value="custom">{t('Custom')}</option>
              </select>
            </label>
            <label class="field run-field" hidden={!customMemory}><span class="label">{t('Maximum memory (GiB)')}</span>
              <input id="audit-memory" type="number" min="2.5" step="any" inputmode="decimal" required aria-label={t('Maximum memory (GiB)')}
                aria-describedby="audit-memory-minimum" disabled={!customMemory || restoring || starting}
                value={memoryText} oninput={event => memoryText = event.currentTarget.value} />
              <span class="run-hint" id="audit-memory-minimum">{t('Minimum 2.5 GiB.')}</span>
            </label>
            <p class="run-hint" id="audit-memory-hint">{t(customMemory
              ? 'This limit applies only to this audit. Sonjoo may use less when other apps need memory. Browser memory is separate.'
              : 'Sonjoo adjusts to available memory as the audit runs. Browser memory is separate.')}</p>
          </div>
        </div>
      </details>
      <div class="run-profile-advanced">
        {#key selectedProfile}
          <Configuration temporary config={selectedProfile?.config} selected={selectedProfile?.options?.categories} ciDefaults={defaults?.ci} bind:this={configuration} />
        {/key}
      </div>
    </details>
  </div>
  <aside class="run-review" aria-labelledby="audit-review-title">
    <h2 id="audit-review-title" tabindex="-1">{t('Run plan')}</h2>
    <div class="run-intent" aria-live="polite">
      <strong class="run-plan-mode">{modes.find(([key]) => key === mode)[1]}</strong>
      <p class="run-plan-target" hidden={!destination}>
        <bdi dir="ltr" title={destination}>{readableUrl(destination)}</bdi>
        <a href="#audit-address" aria-label={t('Edit starting address')}>{t('Edit')}</a>
      </p>
      <p class="run-hint">{t({
        single: 'Check one URL. Site-wide checks need a website crawl.',
        crawl: 'Follow internal links from your starting page.',
        sitemap: 'Check pages listed in the sitemap without following their links.',
        list: 'Check only the URLs you provide. Links will not expand the list.',
      }[mode])}</p>
    </div>
    <dl class="run-plan">
      <div><dt>{t('Scope')}</dt><dd>{scopeSummary}</dd></div>
      <div><dt>{t('Collection')}</dt><dd>{linked && !privateRun && fields.discoverSitemaps ? t('{collection}, XML sitemaps', { collection }) : collection}</dd></div>
      <div hidden={privateRun}><dt>{t('Search Console')}</dt><dd><a href="#audit-google">{searchSummary}</a></dd></div>
      <div hidden={!crawling}><dt>{t('Keep evidence')}</dt><dd>{evidence && !fields.save ? t('Private captures need a saved report') : kept.join(', ') || t('Off')}</dd></div>
      {#if reviewSummary}<div><dt>{t('AI content review')}</dt><dd>{reviewSummary}</dd></div>{/if}
      <div><dt>{t('Rules')}</dt><dd>{categoryCount
        ? t(categoryCount === 1 ? '{count} selected category' : '{count} selected categories', { count: categoryCount })
        : configuration?.narrowed() ? t('Selected rule patterns') : t('All categories')}</dd></div>
      <div><dt>{t('Crawl profile')}</dt><dd>{selectedProfile?.name ?? t('Application defaults')}</dd></div>
      {#if customMemory}<div><dt>{t('Memory limit')}</dt><dd>{memoryIssue() ? t('Check the limit') : Number(memoryText) + ' GiB'}</dd></div>{/if}
      {#if extractionCount}<div><dt>{t('Custom extraction')}</dt><dd>{t(extractionCount === 1 ? '{count} rule' : '{count} rules', { count: extractionCount })}</dd></div>{/if}
    </dl>
    {@render toggle('save', 'audit-save', 'Save report to history', 'Saved reports support comparisons and recurring crawls.')}
    <p class="run-temporary run-hint" hidden={fields.save}>{t('An unsaved report stays available for up to 15 minutes or until another audit starts.')}</p>
    <div class="run-feedback run-error" role="alert" tabindex="-1" id="audit-input-error" bind:this={fieldError} hidden={!error}><p>{error}</p></div>
    <button type="submit" class="button primary run-submit" id="run-audit" {disabled} bind:this={submit}>{t(starting ? 'Starting…' : 'Run audit')}</button>
    {#if importing}<button type="button" onclick={() => importing.abort()}>{t('Cancel')} {t('· Search Console')}</button>{/if}
    <details class="run-disclosure mt-3">
      <summary>{t('Export for AI or connect via MCP')}</summary>
      <p class="run-hint pt-2">{t('After the audit, download a report for ChatGPT, Claude or Gemini. No API key needed.')}</p>
      <div class="row mt-2 text-sm">
        <a href="https://sajaddehshiri.ir/sonjoo-seo-audit/ai/review-reports/#export-a-report" target="_blank" rel="noopener noreferrer">{t('How it works')}</a>
        <a href="https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/" target="_blank" rel="noopener noreferrer">{t('Set up MCP')}</a>
      </div>
    </details>
  </aside>
</form>
