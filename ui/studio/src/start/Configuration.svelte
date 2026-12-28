<script>
  import { t } from '../../../workbench/locale.js';
  import { untrack } from 'svelte';
  import { getInfo } from '../../../workbench/core.js';
  import RuleSettings from './RuleSettings.svelte';

  // A new profile gets a new editor. Defaults can arrive after editing starts.
  let { config = {}, selected = [], ciDefaults, temporary = false } = $props();
  const title = label => temporary ? t('{label} for this audit', { label: t(label) }) : t(label);
  const filters = [
    ['include', 'Include URL patterns', 'For example, /products/**.'],
    ['exclude', 'Exclude URL patterns', 'For example, /account/**.'],
    ['exclude_link_selectors', 'Skip links by CSS selector', 'Match the link or any ancestor, such as nav or footer. Other links to the same URL, seeds and sitemaps still count.'],
    ['allow_query_params', 'Allowed query parameters'], ['drop_query_prefixes', 'Dropped query prefixes'],
  ];
  const fields = {
    crawler: ['missing_route_prefixes', 'comparison_agents', ...filters.map(([key]) => key)],
    rules: ['enable', 'disable'],
  };
  const flags = ['compare_crawler_responses', 'check_slash_variants'];
  const thresholds = [['fail_under', 'Minimum score'], ['min_coverage', 'Minimum coverage (%)']];
  let lines = $state(untrack(() => Object.fromEntries(Object.entries(fields).flatMap(([section, keys]) =>
    keys.map(key => [key, (config[section]?.[key] ?? []).join('\n')])))));
  let checks = $state(untrack(() => Object.fromEntries(flags.map(key => [key, config.crawler?.[key] === true]))));
  let limits = $state(untrack(() => ({ ...config.ci })));
  let selection = $state(untrack(() => [...selected]));
  let categoriesList = $state.raw(null);
  let loading = $state(false);
  let error = $state('');
  let repairs;
  const parse = key => lines[key].split(/\r?\n/).map(line => line.trim()).filter(Boolean);

  async function loadCategories(event) {
    if (!event.currentTarget.open || categoriesList || loading) return;
    loading = true;
    error = '';
    try {
      categoriesList = (await getInfo()).categories ?? [];
    } catch (failure) { error = failure.message; }
    finally { loading = false; }
  }

  function reset() {
    if (!ciDefaults || !confirm(t('Run all categories and rules, restore default priorities and classifications, and remove required rules and custom CI thresholds?'))) return;
    selection = [];
    lines.enable = '*';
    lines.disable = '';
    limits = { ...ciDefaults };
    repairs.reset();
  }

  export function categories() { return [...selection]; }

  export function narrowed() {
    return parse('enable').some(pattern => pattern !== '*') || parse('disable').length > 0;
  }

  export function changed() {
    const patch = {};
    for (const key of flags) {
      if (checks[key] !== (config.crawler?.[key] === true)) (patch.crawler ??= {})[key] = checks[key];
    }
    for (const [section, keys] of Object.entries(fields)) {
      for (const key of keys) {
        const value = parse(key);
        if (JSON.stringify(value) !== JSON.stringify(config[section]?.[key] ?? [])) (patch[section] ??= {})[key] = value;
      }
    }
    for (const [key] of thresholds) {
      if (ciDefaults && key in limits && limits[key] !== (config.ci?.[key] ?? ciDefaults[key])) {
        (patch.ci ??= {})[key] = limits[key] ?? null;
      }
    }
    const overrides = repairs.changed();
    if (Object.keys(overrides).length) (patch.rules ??= {}).override = overrides;
    return patch;
  }
</script>

{#snippet line(key, label, hint)}
  <label class="field profile-field"><span class="label">{t(label)}</span>
    <textarea dir="ltr" rows="2" spellcheck="false" bind:value={lines[key]}></textarea>
    {#if hint}<small class="muted">{t(hint)}</small>{/if}
  </label>
{/snippet}

<details class="run-disclosure profile-disclosure">
  <summary><span>{title('URL filters')}</span></summary>
  <div class="run-disclosure-body profile-section">
    <p class="muted">{t('Enter one pattern or parameter name per line.')}</p>
    <label class="run-toggle"><input type="checkbox" bind:checked={checks.check_slash_variants} />
      <strong>{t('Check alternate trailing slashes (up to 8 extra requests)')}</strong></label>
    {@render line('missing_route_prefixes','Missing-page probes · up to four paths','One prefix per line, such as /products/. Leave empty to disable extra requests. Linked crawls only.')}
    <label class="run-toggle"><input type="checkbox" bind:checked={checks.compare_crawler_responses} />
      <strong>{t('Compare simulated crawler responses')}</strong></label>
    {@render line('comparison_agents','Crawler profiles','Leave blank for all or enter one per line. Googlebot, bingbot, OAI-SearchBot, GPTBot, ClaudeBot, PerplexityBot, Applebot.')}
    <div class="profile-grid">{#each filters as field}{@render line(field[0], field[1], field[2])}{/each}</div>
  </div>
</details>
<details class="run-disclosure profile-disclosure">
  <summary><span>{title('Rule selection')}</span></summary>
  <div class="run-disclosure-body profile-section">
    <p class="muted">{t('By default all rules and categories run. Use one pattern per line, with * as a wildcard. Excluding checks can remove security findings and change scoring coverage.')}</p>
    <details class="profile-category-menu" ontoggle={loadCategories} data-loaded={categoriesList ? 'true' : undefined}>
      <summary>{t('Select categories')}</summary>
      <div class="profile-category-list">
        {#if error}<p role="alert">{error}</p><p>{t('Close and reopen the section to retry.')}</p>
        {:else if loading}<p role="status">{t('Loading categories…')}</p>
        {:else}
          {#each categoriesList ?? [] as {id, name} (id)}
            <label class="run-toggle"><input type="checkbox" value={id} bind:group={selection} /><strong>{t(name)}</strong></label>
          {/each}
        {/if}
      </div>
    </details>
    <div class="profile-grid">{@render line('enable', 'Include rule patterns')}{@render line('disable', 'Exclude rule patterns')}</div>
  </div>
</details>
<RuleSettings title={title('Repair priorities and classification')} overrides={config.rules?.override} bind:this={repairs} />
<details class="run-disclosure profile-disclosure">
  <summary><span>{title('CI policy')}</span></summary>
  <div class="run-disclosure-body profile-section">
    <p class="muted">{t('Set required rules under Repair priorities and classification. Thresholds affect CI results only.')}</p>
    <div class="profile-grid">
      {#each thresholds as [key, label]}
        <label class="field profile-field"><span class="label">{t(label)}</span>
          <input type="number" min="0" max="100" step="any" required value={key in limits ? limits[key] : ciDefaults?.[key]}
            oninput={event => limits[key] = event.currentTarget.valueAsNumber} />
        </label>
      {/each}
    </div>
    <button type="button" class="button" onclick={reset}>{t('Restore rule and CI defaults')}</button>
  </div>
</details>
