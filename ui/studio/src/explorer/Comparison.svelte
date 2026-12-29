<script>
  import { tick, untrack, onDestroy } from 'svelte';
  import { SvelteMap } from 'svelte/reactivity';
  import { api, reportHref } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { reportOption, updateFocus } from './comparison.js';
  import EvidenceDisclosure from './EvidenceDisclosure.svelte';
  import AuditComparison from './AuditComparison.svelte';
  import CrawlComparison from './CrawlComparison.svelte';

  let { crawl, context } = $props();
  const kind = untrack(() => crawl ? 'crawl' : 'compare');
  const currentDomain = $derived(context.audit?.domain);
  const selectorId = $derived(crawl ? 'crawl-against' : 'audit-against');
  const archivePageSize = 100;
  const reports = new SvelteMap();
  const groups = $derived([
    ['Same domain', [...reports].filter(([, report]) => report.same)],
    [currentDomain ? 'Other domains' : 'Saved reports', [...reports].filter(([, report]) => !report.same)],
  ]);

  let root, select, more, retry = $state(), retryDefault = $state();
  let archiveOffset = 0;
  let loading = $state(false), hasMore = $state(false);
  let archiveError = $state('');
  let against = $state(''), mapping = $state('');
  let restoredMapping = $state(false);
  let finding = $state(false), noEarlierAudit = $state(false);
  let baselineError = $state(''), error = $state('');
  let result = $state.raw(null);
  let request = $state.raw(null);
  const archive = new AbortController();
  const hint = $derived(finding ? t('Finding the preceding audit for this domain…')
    : noEarlierAudit && reports.size ? t('No earlier audit for this domain. Choose a baseline from your saved reports.') : '');
  const status = $derived(request ? t('Running comparison…') : result ?
    t(crawl ? 'Crawl comparison ready.' : 'Audit comparison ready.') : hint);

  onDestroy(() => {
    request?.abort();
    archive.abort();
  });

  function addReports(audits) {
    for (const audit of audits) {
      if (!audit.auditId || audit.auditId === context.id || reports.has(audit.auditId) || (crawl && !audit.hasCrawlInventory)) continue;
      reports.set(audit.auditId, { same: currentDomain && currentDomain === audit.domain, label: reportOption(audit) });
    }
  }

  async function loadArchive() {
    if (loading) return;
    loading = true;
    const active = document.activeElement === more;
    const query = new URLSearchParams({ status: 'completed', includeValidation: 'false', limit: archivePageSize, offset: archiveOffset });
    try {
      const audits = await api('/api/audits?' + query, { signal: archive.signal });
      addReports(audits);
      archiveOffset += audits.length;
      hasMore = audits.length === archivePageSize;
      archiveError = '';
      if (active && !hasMore) {
        await tick();
        updateFocus(more, select);
      }
    } catch (failure) {
      archiveError = failure.message;
      hasMore = true;
    } finally { loading = false; }
  }

  async function loadDefault() {
    if (crawl) return;
    const previous = retryDefault;
    const restore = previous === document.activeElement;
    finding = true;
    baselineError = '';
    try {
      const data = await api(context.base + '/compare', { signal: archive.signal });
      if (!finding || !data.previous) return;
      addReports([data.previous]);
      against = data.previous.auditId;
      result = { data };
    } catch (failure) {
      if (!finding) return;
      if (failure.status === 404 && failure.message === t('No earlier audit of this domain')) noEarlierAudit = true;
      else baselineError = failure.message;
    } finally {
      finding = false;
      if (restore) {
        await tick();
        updateFocus(previous, baselineError ? retryDefault : select);
      }
    }
  }

  async function loadSelected() {
    finding = noEarlierAudit = false;
    error = baselineError = '';
    request?.abort();
    request = null;
    result = null;
    const params = new URLSearchParams(crawl ? context.crawlSelection : undefined);
    const label = reports.get(against)?.label;
    if (!root.closest('[hidden]')) {
      history.replaceState({ comparison: { kind, against, label, selection: params.toString(), mapping } }, '');
    }
    if (!against) return;
    const previous = retry;
    const restore = previous === document.activeElement;
    const controller = request = new AbortController();
    try {
      params.set('against', against);
      if (crawl && mapping.trim()) {
        const pairs = mapping.trim().split(/\n+/).map(line => line.trim().split(/\s+/));
        if (pairs.some(pair => pair.length !== 2)) throw Error(t('Provide two absolute URLs on each line.'));
        params.set('urlMap', JSON.stringify(pairs));
      }
      const data = await api(context.base + '/' + kind + '?' + params, { signal: controller.signal });
      if (request === controller) result = { data, params, label };
    } catch (failure) {
      if (request === controller) error = failure.message;
    } finally {
      if (request === controller) {
        request = null;
        if (restore) {
          await tick();
          updateFocus(previous, error ? retry : select);
        }
      }
    }
  }

  export async function start() {
    const saved = history.state?.comparison;
    if (saved?.kind === kind && saved.against) {
      against = saved.against;
      reports.set(against, { label: saved.label });
      if (crawl) {
        context.crawlSelection = new URLSearchParams(saved.selection);
        mapping = saved.mapping ?? '';
        restoredMapping = !!mapping;
      }
    }
    await Promise.all([loadArchive(), against ? loadSelected() : loadDefault()]);
  }

  export function refresh() {
    if (against) loadSelected();
  }
</script>

<header class="report-section-heading investigation-heading">
  <h2 tabindex="-1">{t(crawl ? 'Compare crawl URLs' : 'Compare audits')}</h2>
  {#if crawl}<p>{t('Pages filters apply to each crawl separately. Removed URLs may still exist outside the selection.')}</p>{/if}
</header>

{#if !crawl && !context.retained}
  <EvidenceDisclosure label={t('Compare multiple sites')} detail={false}>
    {#await import('../library/CompareSites.svelte') then module}
      <module.default {context}/>
    {:catch failure}
      <p role="alert">{failure.message}</p>
    {/await}
  </EvidenceDisclosure>
{/if}

<div class="investigation-audit-comparison" bind:this={root}>
  <div class="investigation-stack">
    <div class="investigation-baseline-controls">
      <div class="investigation-picker">
        <div class="field investigation-field">
          <label for={selectorId}>{t(crawl ? 'Baseline crawl' : 'Baseline audit')}</label>
          <select id={selectorId} disabled={!reports.size} bind:this={select} bind:value={against} onchange={loadSelected}>
            <option value="">{t(crawl ? 'Choose a saved crawl' : 'Choose a saved audit')}</option>
            {#each groups as [group, entries]}
              {#if entries.length}
                <optgroup label={t(group)}>
                  {#each entries as [id, report] (id)}<option value={id}>{report.label}</option>{/each}
                </optgroup>
              {/if}
            {/each}
          </select>
        </div>
        <button type="button" bind:this={more} hidden={!hasMore} aria-disabled={loading} onclick={loadArchive}>
          {t(archiveError ? 'Retry loading reports' : 'Load more reports')}
        </button>
      </div>
      <p class="investigation-result-status" role="status">
        {#if loading}{t('Loading saved reports…')}
        {:else if archiveError}{t('Could not load saved reports.')} {archiveError}
        {:else if !reports.size && !hasMore}{t(crawl ? 'Save another crawl to compare.' : 'Save another audit to compare.')}{/if}
      </p>
      <div class="investigation-default-feedback">
        {#if hint}<p class="investigation-result-status" aria-hidden="true">{hint}</p>{/if}
        {#if baselineError}
          <p role="alert" class="investigation-notice investigation-problem">{baselineError}</p>
          <button type="button" bind:this={retryDefault} onclick={loadDefault}>{t('Retry finding previous audit')}</button>
        {/if}
      </div>
    </div>
    {#if crawl}
      <EvidenceDisclosure label={t('Map authorized staging and production URLs')} expanded={restoredMapping} detail={false}>
        <div>
          <div class="field investigation-field">
            <label for="crawl-url-map">{t('Baseline and current URL pairs')}</label>
            <textarea id="crawl-url-map" rows="2" maxlength="4096" dir="ltr" bind:value={mapping}
              placeholder="https://staging.example.org/test/ https://example.org/"></textarea>
          </div>
          <p>{t('One space-separated pair per line, up to 16. Use trailing slashes for directories. Leave empty for exact URLs. No sites are contacted.')}</p>
          <button type="button" onclick={loadSelected}>{t('Apply URL mapping')}</button>
        </div>
      </EvidenceDisclosure>
    {/if}
    <p class="sr-only" role="status">{status}</p>
    <div id={crawl ? 'crawl-changes' : 'audit-changes'} class="investigation-comparison-output" aria-busy={request ? 'true' : undefined}>
      {#if request}
        <p class="investigation-result-status" aria-hidden="true">{status}</p>
      {:else if error}
        <p role="alert" class="investigation-notice investigation-problem">{error}</p>
        <button type="button" data-comparison-retry="true" bind:this={retry} onclick={loadSelected}>{t('Retry comparison')}</button>
      {:else if result}
        {#if crawl}
          <dl class="investigation-audit-strip">
            <div><dt>{t('Baseline crawl')}</dt><dd><a href={reportHref(against) + '#crawl-explorer'}>{result.label}</a></dd></div>
            <div><dt>{t('Current crawl')}</dt><dd><a href="#crawl-explorer">{reportOption(context.audit)}</a></dd></div>
          </dl>
          <CrawlComparison data={result.data} params={result.params} {context}/>
        {:else}
          <AuditComparison data={result.data} {context}/>
        {/if}
      {/if}
    </div>
  </div>
</div>
