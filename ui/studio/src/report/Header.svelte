<script>
  import { menu } from './menu.js';
  import { tick } from 'svelte';
  import { api, counted, formatDate, reportHref, safeAddress, scoringModelLabel } from '../../../workbench/core.js';
  import { t, isolateLtr } from '../../../workbench/locale.js';
  import { sheetDialog } from '../../../workbench/sheets.js';
  import Icon from '../Icon.svelte';
  import CrawlReviewResults from '../explorer/CrawlReviewResults.svelte';
  import Branding from './Branding.svelte';
  import Exports from './Exports.svelte';
  import AiExport from './AiExport.svelte';

  let { context, site, date, titleAddress, rerun, section, remember } = $props();
  const { audit, result, id, retained, saveFailed, base } = $derived(context);
  const validation = $derived(result.extras?.fixValidation);
  const review = $derived(result.run?.reviewRunId ?? audit?.run?.reviewRunId);
  const version = $derived(result.run?.scoringVersion ?? result.scoringVersion ?? audit?.run?.scoringVersion ?? audit?.scoringVersion);
  const crawl = $derived(result.run?.crawl ?? audit?.run?.crawl);
  const scope = $derived({ sitemap:t('XML sitemap'), linked:t('Website crawl'), list:t('URL list') }[result.extras?.crawlIndex?.scope?.mode]
    ?? (crawl === false ? t('Single page') : crawl ? t('Website crawl') : null));
  const label = $derived(retained ? saveFailed ? t('Automatic save failed') : t('Temporary report')
    : validation ? t('Fix validation') : audit?.source === 'schedule' ? t('Scheduled crawl') : t('Saved report'));
  let saving = $state(false);
  let failed = $state(false);
  let recent = $state.raw();
  let current = $state('');
  let formats, picker = $state(), toggle, saveButton = $state(), branding;

  function destination(row) {
    const hash = row.source === 'validation' ? '#fix-validation'
      : current && !['report','fix-validation'].includes(current) ? '#' + current : '';
    return reportHref(row.auditId) + hash;
  }
  function lookup() {
    if (!picker.open) return;
    current = section();
    recent = api('/api/audits?' + new URLSearchParams({domain:site, limit:8}))
      .then(rows => rows.filter(row => row.auditId !== id));
  }
  function sheets() {
    formats.open = false;
    toggle.focus();
    sheetDialog({
      label: ('Audit · ' + (site || id)).slice(0, 110),
      description: 'Create a new spreadsheet from this audit. Existing files stay unchanged.',
      prepare: (title, _, signal) => api(base + '/export?format=sheets', {
        signal, method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify({title}),
      }),
    });
  }
  function brand(format) {
    formats.open = false;
    branding.open(format);
  }
  async function save() {
    saving = true;
    failed = false;
    try {
      const saved = await api(base + '/save', {method:'POST'});
      location.assign(reportHref(saved.auditId) + location.hash);
    } catch {
      failed = true;
      saving = false;
      await tick();
      saveButton.focus();
    }
  }
  function outside(event) {
    for (const node of document.querySelectorAll('.report-downloads[open]')) if (node.open && !node.contains(event.target)) node.open = false;
  }
</script>

<svelte:document onclick={outside}/>
<header class="report-header">
  <div class="report-heading">
    <div class="report-identity">
      <h1>{t('Audit report')}</h1>
      {#if site}
        <details class="report-downloads report-picker" {@attach menu} bind:this={picker} ontoggle={lookup}>
          <summary aria-label={t('Switch audit, {date}',{date:formatDate(date)})}>
            <Icon name="schedule" size={16}/><time datetime={date}>{formatDate(date)}</time>
          </summary>
          <ul class="report-download-menu" aria-label={t('Recent audits for {site}',{site:isolateLtr(site)})}>
            {#await recent}
              <li role="status">{t('Looking up recent audits…')}</li>
            {:then rows}
              {#each rows ?? [] as row (row.auditId)}
                <li><a href={destination(row)} onclick={e => row.source !== 'validation' && remember(e,current)}>
                  <strong>{formatDate(row.completedAt ?? row.startedAt)}</strong>
                  <span>{row.source === 'validation' ? t('Fix validation') : counted(row.pagesAudited,'page')}</span>
                  <bdi>{row.startUrl || row.domain}</bdi><code>{row.auditId}</code>
                </a></li>
              {:else}
                <li role="status">{t('No other reports for this site.')}</li>
              {/each}
            {:catch error}
              <li role="status">{t('Could not load recent audits. ')}{error.message}</li>
            {/await}
            <li><a href={'/history?' + new URLSearchParams({domain:site})}>{t('All reports for {site}',{site:isolateLtr(site)})}</a></li>
          </ul>
        </details>
      {:else if date}<time datetime={date}>{formatDate(date)}</time>{/if}
    </div>
    {#if titleAddress}
      <div class="report-address" title={titleAddress}>
        {#if safeAddress(titleAddress)}<a href={safeAddress(titleAddress)} dir="ltr" rel="noopener noreferrer" target="_blank">{titleAddress}</a>
        {:else}<span>{titleAddress}</span>{/if}
      </div>
    {/if}
  </div>
  <div class="row report-tools">
    {#if retained}
      <button class="button primary" id="save-audit-report" disabled={saving} bind:this={saveButton} onclick={save}>{t(saving?'Saving report…':'Save report')}</button>
    {/if}
    <a class="button" href={rerun}>{t('Audit again')}</a>
    <AiExport {base}/>
    <Branding bind:this={branding} {context} restore={() => toggle.focus()}/>
    <details class="report-downloads" bind:this={formats} {@attach menu}>
      <summary class="button" bind:this={toggle}><Icon name="download" size={16}/>{t('Export report')}</summary>
      <ul class="report-download-menu"><Exports {base} pdf={context.pdfAvailable} {sheets} {brand}/></ul>
    </details>
    {#if failed}<p class="report-feedback" role="alert">{t('Could not save this report. Retry or export a copy before opening another audit.')}</p>{/if}
  </div>
</header>
<div class="report-record">
  <span class="report-chip" data-tone={saveFailed?'warn':'record'}>{label}</span>
  {#if (result.run?.networkProfile ?? audit?.run?.networkProfile)?.authenticated}<strong>{t('Private · signed-in observations')}</strong>{/if}
  {#if scope}<span>{scope}</span>{/if}
  <span>{scoringModelLabel(version)}</span>
  {#if validation && Number.isFinite(result.overallScore)}<span>{t('Score covers the selected checks.')}</span>{/if}
  {#if result.completionState === 'completed-with-gaps'}<span class="report-chip" data-tone="warn">{t('Completed with gaps')}</span>{/if}
  {#if retained}
    <span>{t('An unsaved report stays available for up to 15 minutes or until another audit starts.')}
      {#if saveFailed}{t('Retry saving or export a copy.')}{/if}</span>
  {/if}
  <bdi class="report-id">{id}</bdi>
</div>
{#if review}<CrawlReviewResults audit={review}/>{/if}
