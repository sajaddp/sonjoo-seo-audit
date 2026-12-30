<script>
  import { tick, untrack, onDestroy } from 'svelte';
  import { t, isolateLtr, language } from '../../../workbench/locale.js';
  import { api, safeAddress, urlDetailHref } from '../../../workbench/core.js';
  import Evidence from './Evidence.svelte';
  import { structuredEvidence } from './evidence.js';
  import { statusLabels } from './rules.js';
  let props = $props();
  const { context, entry, from, referring = false, evidence } = untrack(()=>props);
  const { findingMessage, ruleStatus, reasons, scoringRoleLabels } = evidence;
  const {row} = entry;
  const size = 10;
  const number = new Intl.NumberFormat(language);
  let serial = 0;
  let offset = $state(0), retryOffset = $state(0), total = $state(0);
  let affected = $state(referring), loading = $state(false), retry = $state(false), loaded = $state(false);
  let list = $state(), heading = $state(), root = $state();
  const samples = row.samplePages?.length ? row.samplePages
    : row.details?.pageUrl ? [{pageUrl:row.details.pageUrl,status:row.status,scoringRole:row.scoringRole,advisory:row.advisory,reason:row.reason}] : [];
  let results = $state.raw(referring ? [] : samples);
  let status = $state(!samples.length || referring ? '' : samples.length < (row.totalPages ?? samples.length)
    ? t(samples.length === 1 ? '{count} example page' : '{count} example pages',{count:samples.length}) : t('Page results'));
  onDestroy(()=>{serial++;});

  async function load(start) {
    const request = ++serial;
    status = t('Loading page evidence…');
    loading = true;
    const query = new URLSearchParams({limit:size,offset:start});
    if (affected) query.set('status','issues');
    try {
      const data = await api(context.base+'/rules/'+encodeURIComponent(entry.id)+'/pages?'+query);
      if (request !== serial) return;
      const moveFocus = root.contains(document.activeElement) && document.activeElement.tagName === 'BUTTON';
      offset = start;
      results = data.pages ?? [];
      total = data.total ?? 0;
      status = total ? t(total === 1 ? '{range} of {count} page' : '{range} of {count} pages', {
        range: isolateLtr(number.format(offset + 1) + '–' + number.format(offset + results.length)), count: number.format(total),
      }) : t('No matching page results.');
      retry = false;
      loaded = true;
      await tick();
      if (request === serial && moveFocus) (list.childElementCount || !heading ? list : heading).focus();
    } catch (error) {
      if (request !== serial) return;
      status = error.message || t('Could not load page evidence.');
      retry = true;
      retryOffset = start;
    } finally {
      if (request === serial) loading = false;
    }
  }
</script>

{#snippet pages()}
  <section class="report-evidence-pages" bind:this={root}>
    {#if !referring}<h4 tabindex="-1" bind:this={heading}>{t('Pages checked by this rule')}</h4>{/if}
    <div class="row">
      {#if retry || (!referring && !loaded)}
        <button class="button" aria-disabled={loading || undefined} onclick={()=>!loading && load(retryOffset)}>{t(retry?'Retry loading page evidence':'Load page-level evidence')}</button>
      {/if}
      {#if !referring && ['fail','warn'].includes(entry.status)}
        <label class="report-check"><input type="checkbox" checked={affected} onchange={event=>{affected=event.currentTarget.checked;load(0);}}/>{t('Issues only')}</label>
      {/if}
    </div>
    <p class="muted report-inline-status" role="status">{status}</p>
    <ul class="report-page-results" tabindex="-1" aria-label={t('Page evidence')} bind:this={list}>
      {#each results as page}
        {#if page.pageUrl}
          {const outcome = $derived(ruleStatus(page))}
          {const message = $derived(findingMessage(page))}
          <li>
            <div>
              {#if safeAddress(page.pageUrl)}<a href={safeAddress(page.pageUrl)} dir="ltr" rel="noopener noreferrer" target="_blank">{page.pageUrl}</a>
              {:else}<span>{page.pageUrl}</span>{/if}
              <span class="report-chip" data-tone={outcome}>{t(statusLabels[outcome]) ?? outcome ?? '—'}</span>
              {#if context.architectureAvailable && safeAddress(page.pageUrl)}
                <a href={urlDetailHref(page.pageUrl, from, entry.id === 'links-broken-internal' ? entry.id : undefined)} class="report-inspect-url" aria-label={t('Inspect URL')+' '+isolateLtr(page.pageUrl)}>{t('Inspect URL')}</a>
              {/if}
            </div>
            {#if scoringRoleLabels[page.scoringRole]}<span class="muted">{scoringRoleLabels[page.scoringRole]}</span>{/if}
            {#if message}<p class="muted" dir="auto">{message}</p>{/if}
            {#if page.reason}<p class="muted">{reasons[page.reason] ?? page.reason.replaceAll('-',' ')}</p>{/if}
            <Evidence data={structuredEvidence(page.details)}/>
          </li>
        {/if}
      {/each}
    </ul>
    {#if total > size}
      <div class="row report-pagination">
        <button class="button" disabled={!offset} aria-disabled={loading || undefined} onclick={()=>!loading && load(Math.max(0,offset-size))}>{t('Previous pages')}</button>
        <button class="button" disabled={offset+results.length>=total} aria-disabled={loading || undefined} onclick={()=>!loading && load(offset+size)}>{t('Next pages')}</button>
      </div>
    {/if}
  </section>
{/snippet}
{#if referring}
  <details class="report-disclosure" ontoggle={event=>{if(event.currentTarget.open && !serial) load(0);}}>
    <summary>{t('Inspect referring pages')}</summary>{@render pages()}
  </details>
{:else if row.totalPages || samples.length}
  {@render pages()}
{/if}
