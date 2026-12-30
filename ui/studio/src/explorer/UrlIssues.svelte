<script>
  import { t } from '../../../workbench/locale.js';
  import { issueAction, issueAdvice } from '../../../workbench/core.js';
  import { affectedResources, count, sectionMessage } from '../../../workbench/url-detail.js';
  import EvidencePage from './EvidencePage.svelte';
  import Disclosure from './EvidenceDisclosure.svelte';
  import ValidationAction from './ValidationAction.svelte';

  let { section, row, options } = $props();
  let context = $derived(options.context);
  let measured = $derived(section.counts ?? {});
  let metrics = $derived([
    ['Failed', measured.failed], ['Warnings', measured.warnings], ['Advisory', measured.advisory],
    ['Passed', measured.passed], ['Not measured', measured.unmeasured],
  ].filter(([, value]) => Number.isFinite(value)));
  let items = $derived(section.items ?? []);
  let previewSize = $derived(Math.min(3, items.length));
  let rest = $derived({ ...section, items: items.slice(previewSize) });

  function technical(details) {
    const json = JSON.stringify(details, null, 2);
    return json.length > 20000 ? json.slice(0, 20000) + '\n' + t('Full evidence is available in the report JSON.') : json;
  }

  function load(offset, limit) { return options.loadSection('findings', offset, limit); }
</script>

{#snippet issues(values)}
  <ul class="url-detail-issues">
    {#each values as issue}
      {const advisory = $derived(issue.advisory || issue.status === 'advisory')}
      {const failed = $derived(issue.status === 'fail')}
      {const name = $derived(t(issueAction(issue) || issue.ruleName || issue.ruleId || 'Finding'))}
      {const advice = $derived(t(issueAdvice(issue, issue.recommendation)))}
      {const destination = $derived(options.ruleHref?.(issue))}
      {const workbook = $derived(!advisory && context?.base && issue.ruleId && (failed || issue.status === 'warn'))}
      {const resources = $derived(affectedResources(issue.details, row.finalUrl ?? row.url))}
      <li class="url-detail-issue" data-selected={options.selectedRule && issue.ruleId === options.selectedRule ? '' : undefined}>
        <div class="url-detail-issue-head">
          <h4>{name}</h4>
          <span class="pill {advisory ? '' : failed ? 'danger' : 'warning'}">{t(advisory ? 'Advisory' : failed ? 'Failed' : issue.status === 'warn' ? 'Warning' : 'Finding')}</span>
        </div>
        {#if issue.message}<p dir="auto">{t(issue.message)}</p>{/if}
        {#if advice}<p class="url-detail-recommendation"><strong>{t('Suggested fix')}</strong> <bdi>{advice}</bdi></p>{/if}
        {#if resources.length}
          <div class="url-detail-issue-resources">
            <h5>{t('Affected resources')}</h5>
            <ul>
              {#each resources as [href, status]}
                <li>
                  <a class="investigation-address" {href} target="_blank" rel="noopener noreferrer">{href}</a>
                  {#if Number.isInteger(status)}<span class="muted">HTTP {status}</span>{/if}
                </li>
              {/each}
            </ul>
          </div>
        {/if}
        {#if destination || workbook}
          <div class="url-detail-issue-actions">
            {#if destination}
              {const action = $derived(t(destination.startsWith('#fix-') ? 'Open in prioritized fixes' : 'Open rule evidence'))}
              <a class="url-detail-inspect" href={destination} aria-label={t('{action} for {name}', { action, name })}>{action}</a>
            {/if}
            {#if workbook}
              <a class="url-detail-inspect" href={context.base + '/export?' + new URLSearchParams({ format: 'xlsx', ruleId: issue.ruleId })}
                aria-label={t('{action} for {name}', { action: t('Download issue workbook'), name })}>{t('Download issue workbook')}</a>
            {/if}
          </div>
        {/if}
        {#if context && !advisory}
          <ValidationAction {context} selection={{ ruleId: issue.ruleId, url: row.url }} name={t('{action} for {name}', { action: t('Validate fix'), name })}/>
        {/if}
        {#if issue.details && Object.keys(issue.details).some(key => key !== 'pageUrl')}
          <Disclosure label={t('Technical evidence')} class="url-detail-issue-evidence">
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (scrollable technical evidence) -->
            <pre class="url-detail-technical" tabindex="0" aria-label={t('{action} for {name}', { action: t('Technical evidence'), name })}>{technical(issue.details)}</pre>
          </Disclosure>
        {/if}
      </li>
    {/each}
  </ul>
{/snippet}

<section class="url-detail-section" aria-labelledby="crawl-url-findings-title">
  <h3 id="crawl-url-findings-title" tabindex="-1">{t('SEO issues')}</h3>
  {#if section.state !== 'measured'}
    <p class="url-detail-note">{sectionMessage(section)}</p>
  {:else}
    {#if metrics.length}
      <dl class="url-detail-facts url-detail-issue-counts">
        {#each metrics as [label, value]}<div><dt>{t(label)}</dt><dd>{count(value)}</dd></div>{/each}
      </dl>
    {/if}
    {#if !items.length}
      <p class="url-detail-note">{t(section.total ? 'Issue evidence is unavailable.' : 'No issues were recorded on this URL.')}</p>
    {:else if options.selectedRule}
      <EvidencePage initial={section} label={t('SEO issues')} empty={t('No issues were recorded on this URL.')}
        initialOffset={section.offset} {load} children={issues}/>
    {:else}
      {@render issues(items.slice(0, previewSize))}
      {#if section.total > previewSize}
        <Disclosure label={t('More issues')} size={section.total - previewSize}>
          <EvidencePage initial={rest} label={t('More SEO issues')} empty={t('No additional issue evidence was recorded.')}
            start={previewSize} limit={rest.items.length || 25} {load} children={issues}/>
        </Disclosure>
      {/if}
    {/if}
  {/if}
</section>
