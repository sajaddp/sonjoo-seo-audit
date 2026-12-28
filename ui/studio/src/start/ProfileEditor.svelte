<script>
  import { tick, untrack } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { api } from '../../../workbench/core.js';
  import { normalizeWebsiteAddress, profileRendering, profileScope } from '../../../workbench/profiles.js';
  import Configuration from './Configuration.svelte';
  import MobileBudget from './MobileBudget.svelte';
  import SettingsSearch from './SettingsSearch.svelte';
  import RobotsPolicy from './RobotsPolicy.svelte';
  import ExtractionProfile from './ExtractionProfile.svelte';

  let { site, profile, defaults, onSave, onCancel, heading = $bindable() } = $props();
  const current = untrack(() => profile?.options ?? {});
  const config = untrack(() => profile?.config ?? {});
  const crawler = config.crawler ?? {};
  const rules = config.rules ?? {};
  const renderSettings = crawler.rendering ?? {};
  const fields = $state(untrack(() => ({
    name: profile?.name ?? '', address: profile?.url ?? site, scope: profile ? profileScope(current) : 'crawl',
    list: current.urlList ?? '', preferred: profile?.isDefault ?? false, rendering: profileRendering(current, defaults.measureCwv),
    sitemaps: current.discoverSitemaps ?? defaults.discoverSitemaps, mobile: current.mobile === true,
    all: current.mobileBudget === 'all', count: current.mobileBudget === 'all' ? 25 : current.mobileBudget ?? 25,
    interaction: current.simulateInteraction === true, staging: current.staging === true, save: current.save !== false,
    external: config.external_links?.enabled !== false, maxPages: current.maxPages ?? defaults.maxPages,
    maxDepth: current.maxDepth ?? '', concurrency: current.concurrency ?? 3, timeout: current.timeout ?? 30000,
    maxDuration: current.maxDuration ?? '', per_host_concurrency: crawler.per_host_concurrency ?? '',
    per_host_delay_ms: crawler.per_host_delay_ms ?? '', agent: crawler.user_agent ?? '', network: crawler.network_profile ?? '',
    actions: (renderSettings.interactions ?? []).map(action => action.scroll ? 'scroll ' + action.scroll : 'mouseover ' + action.mouseover).join('\n'),
    consent: renderSettings.authorize_interactions === true, override: crawler.robots_simulation?.authorized === true,
    simulated: crawler.robots_simulation?.text ?? '',
  })));
  const linked = $derived(fields.scope === 'crawl');
  const listing = $derived(fields.scope === 'list');
  const budget = $derived(fields.scope !== 'single' && fields.rendering && fields.mobile);
  let nameInput, addressInput, configuration, extraction, alert;
  let saving = $state(false);
  let error = $state('');

  function reveal(event) {
    for (let section = event.target.closest('details'); section; section = section.parentElement.closest('details')) section.open = true;
  }

  async function fail(message, target = alert) {
    error = message;
    await tick();
    target?.focus();
  }

  async function saveProfile(event) {
    event.preventDefault();
    if (saving) return;
    error = '';
    const url = normalizeWebsiteAddress(fields.address);
    if (!url || new URL(url).origin !== new URL(site).origin) {
      return fail('Use a starting URL with the same scheme, host, and port as the profile’s site.', addressInput);
    }
    const name = fields.name.trim();
    if (!name) return fail('Enter a profile name.', nameInput);
    const options = { ...current, crawl: fields.scope !== 'single', measureCwv: fields.rendering,
      discoverSitemaps: linked && fields.sitemaps, mobile: fields.rendering && fields.mobile,
      simulateInteraction: fields.scope === 'single' && fields.rendering && fields.interaction, staging: fields.staging,
      save: fields.save, categories: configuration.categories() };
    if (budget) options.mobileBudget = fields.all ? 'all' : Number(fields.count);
    else delete options.mobileBudget;
    if (listing) options.urlList = fields.list;
    else delete options.urlList;
    function optionalNumbers(object, keys) {
      for (const key of keys) {
        if (fields[key] != null && fields[key] !== '') object[key] = Number(fields[key]);
        else delete object[key];
      }
    }
    optionalNumbers(options, ['maxPages', 'concurrency', 'timeout', 'maxDuration']);
    if (linked && fields.maxDepth != null && fields.maxDepth !== '') options.maxDepth = Number(fields.maxDepth);
    else if (linked && current.maxDepth === null) options.maxDepth = null;
    else delete options.maxDepth;
    const overrides = configuration.changed();
    const nextCrawler = { ...crawler, ...overrides.crawler };
    const nextRules = { ...rules, ...overrides.rules };
    if (overrides.rules?.override) nextRules.override = { ...rules.override, ...overrides.rules.override };
    optionalNumbers(nextCrawler, ['per_host_concurrency', 'per_host_delay_ms']);
    if (fields.agent.trim()) nextCrawler.user_agent = fields.agent.trim();
    else delete nextCrawler.user_agent;
    if (fields.network.trim()) nextCrawler.network_profile = fields.network.trim();
    else delete nextCrawler.network_profile;
    const steps = fields.actions.split(/\r?\n/).map(line => line.trim()).filter(Boolean);
    if (steps.length || renderSettings.interactions) {
      const parsed = steps.map(step => {
        if (/^scroll [0-9]+$/.test(step)) return { scroll: Number(step.slice(7)) };
        if (step.startsWith('mouseover ')) return { mouseover: step.slice(10).trim() };
        return null;
      });
      if (steps.length && (!fields.consent || !fields.rendering || parsed.includes(null))) {
        return fail('Enable Chromium, enter scroll or mouseover actions and authorize them.');
      }
      nextCrawler.rendering = { ...renderSettings, interactions: parsed, authorize_interactions: steps.length > 0 };
    }
    if (fields.override) {
      if (!linked || fields.staging) return fail('Local policy simulation requires a website crawl with staging mode off.');
      nextCrawler.robots_simulation = { origin: new URL(site).origin, text: fields.simulated, authorized: true };
    } else delete nextCrawler.robots_simulation;
    const extractionRules = extraction.rules();
    const nextConfig = { ...config, crawler: nextCrawler, rules: nextRules,
      external_links: { ...config.external_links, enabled: fields.external } };
    if (overrides.ci) nextConfig.ci = { ...config.ci, ...overrides.ci };
    if (extractionRules.length || Array.isArray(config.custom?.extract)) {
      nextConfig.custom = { ...config.custom, extract: extractionRules };
    }
    saving = true;
    try {
      await api(profile ? '/api/profiles/' + encodeURIComponent(profile.id) : '/api/profiles', {
        method: profile ? 'PATCH' : 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ url, name, isDefault: fields.preferred, options, config: nextConfig }),
      });
      await onSave();
    } catch (failure) { await fail(failure.message); }
    finally { saving = false; }
  }
</script>

{#snippet number(key, label, min, max, disabled = false)}
  <label class="field profile-field"><span class="label">{t(label)}</span>
    <input type="number" {min} {max} step="1" inputmode="numeric" {disabled} bind:value={fields[key]} />
  </label>
{/snippet}
{#snippet checkbox(key, label, hidden = false)}
  <label class="run-toggle" {hidden}><input type="checkbox" disabled={hidden} bind:checked={fields[key]} /><strong>{t(label)}</strong></label>
{/snippet}

<form class="profile-editor" oninvalidcapture={reveal} onsubmit={saveProfile}>
  <header>
    <h3 tabindex="-1" bind:this={heading}>{profile ? 'Edit crawl profile' : 'New crawl profile'}</h3>
    <p class="muted">{t('Changes apply to future audits and schedules using this profile. Saved reports stay unchanged.')}</p>
  </header>
  <div class="profile-grid">
    <label class="field profile-field"><span class="label">{t('Profile name')}</span>
      <input type="text" required maxlength="80" bind:value={fields.name} bind:this={nameInput} /></label>
    <label class="field profile-field"><span class="label">{t('Starting URL')}</span>
      <input type="text" inputmode="url" required maxlength="2048" bind:value={fields.address} bind:this={addressInput} /></label>
    <label class="field profile-field"><span class="label">{t('Crawl scope')}</span>
      <select bind:value={fields.scope}>
        <option value="crawl">{t('Website crawl')}</option><option value="single">{t('Single page')}</option><option value="list">{t('URL list')}</option>
      </select>
    </label>
    {@render number('maxPages', 'Page limit', 1, Number.MAX_SAFE_INTEGER, !linked)}
  </div>
  <label class="field profile-field" hidden={!listing}><span class="label">{t('URLs, one per line')}</span>
    <textarea rows="4" spellcheck="false" disabled={!listing} required={listing} bind:value={fields.list}></textarea>
    <small class="muted">{t('Every URL must use the same scheme, host, and port as the profile.')}</small>
  </label>
  <div class="profile-toggles">
    {@render checkbox('preferred', 'Use as the site default')}
    {@render checkbox('rendering', 'Render with Chromium')}
    {@render checkbox('sitemaps', 'Discover URLs from XML sitemaps', !linked)}
    {@render checkbox('mobile', 'Mobile parity', !fields.rendering)}
    {@render checkbox('interaction', 'Simulate interaction', !fields.rendering || fields.scope !== 'single')}
  </div>
  <MobileBudget visible={budget} bind:all={fields.all} bind:count={fields.count} />
  <div class="profile-find"><h4>{t('Crawl configuration')}</h4><SettingsSearch /></div>
  <details class="run-disclosure profile-disclosure">
    <summary><span>{t('Fetch and network settings')}</span></summary>
    <div class="run-disclosure-body profile-section">
      <div class="profile-grid">
        {@render number('concurrency', 'Concurrent requests', 1, 20)}
        {@render number('timeout', 'Request timeout (milliseconds)', 1000, 120000)}
        {@render number('maxDuration', 'Crawl time limit (seconds)', 10, 3600)}
        <label class="field profile-field" hidden={!linked}><span class="label">{t('Crawl depth limit')}</span>
          <input type="number" min="0" max="10000" step="1" inputmode="numeric" aria-label={t('Crawl depth limit')}
            aria-describedby="profile-depth-hint" disabled={!linked} bind:value={fields.maxDepth} />
          <small class="muted" id="profile-depth-hint">{t('0 collects only starting URLs. Sitemaps can supply more starting URLs. Leave blank to inherit the configured limit.')}</small>
        </label>
        {@render number('per_host_concurrency', 'Concurrent requests per host', 1, 5)}
        {@render number('per_host_delay_ms', 'Wait between requests to a host (milliseconds)', 0, 60000)}
        <label class="field profile-field"><span class="label">{t('User agent')}</span><input type="text" bind:value={fields.agent} /></label>
        <label class="field profile-field"><span class="label">{t('Local network profile')}</span>
          <input type="text" aria-label={t('Local network profile')} aria-describedby="network-hint" maxlength="48" pattern="[A-Za-z0-9_\-]+" autocomplete="off" bind:value={fields.network} />
          <small class="muted" id="network-hint">{t('Name only. Configure the authorized origin, headers and optional SOCKS5 route in SONJOO_NETWORK_PROFILE on this machine.')}</small>
        </label>
      </div>
      <div class="profile-toggles">
        {@render checkbox('save', 'Save audit reports')}
        {@render checkbox('staging', 'Staging mode')}
        {@render checkbox('external', 'Check external links')}
      </div>
    </div>
  </details>
  <details class="run-disclosure profile-disclosure">
    <summary><span>{t('Browser interactions')}</span></summary>
    <div class="run-disclosure-body profile-section">
      <label class="field profile-field"><span class="label">{t('Actions in order')}</span>
        <textarea dir="ltr" rows="2" spellcheck="false" bind:value={fields.actions}></textarea>
        <small class="muted">{t('One action per line, up to five. Examples include scroll 600 and mouseover #product. Network requests are blocked once actions start. Standard lab metrics are unavailable.')}</small>
      </label>
      {@render checkbox('consent', 'I authorize these browser interactions on this site')}
    </div>
  </details>
  <RobotsPolicy {site} agent={fields.agent} address={fields.address} bind:text={fields.simulated} bind:authorized={fields.override} />
  <Configuration {config} selected={current.categories} ciDefaults={defaults.ci} bind:this={configuration} />
  <ExtractionProfile {site} initial={config.custom?.extract} network={fields.network} bind:this={extraction} />
  <div class="row profile-actions">
    <button type="submit" class="button primary" disabled={saving}>{t(saving ? 'Saving…' : 'Save profile')}</button>
    <button type="button" class="button" onclick={onCancel} disabled={saving}>{t('Cancel')}</button>
    <p class="profile-error" role="alert" tabindex="-1" bind:this={alert}>{error}</p>
  </div>
</form>
