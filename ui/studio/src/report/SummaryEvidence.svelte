<script>
  import { t } from '../../../workbench/locale.js';
  import { safeAddress } from '../../../workbench/core.js';
  import HistoryDisclosure from '../library/HistoryDisclosure.svelte';
  import RankHistory from '../integrations/RankHistory.svelte';
  import CollectionDetails from '../start/CollectionDetails.svelte';
  import SummaryFacts from './SummaryFacts.svelte';
  import ScheduleCrawl from './ScheduleCrawl.svelte';
  import AnswerEvidence from './AnswerEvidence.svelte';
  import SitemapAudit from './SitemapAudit.svelte';
  import CrawlerDiagnostics from './CrawlerDiagnostics.svelte';
  import ExtractionEvidence from './ExtractionEvidence.svelte';

  let { context, setup, settings, scope } = $props();
  const result = $derived(context.result);
  const extras = $derived(result.extras ?? {});
  const simulation = $derived(extras.crawl?.robotsSimulation);
  const amp = $derived(extras.ampValidation);
  const skipped = $derived(extras.linkExclusions);
  const page = $derived(result.page);
  let social = $state();
  let rank = $state();
  let error = $state('');

  function decision(row) {
    return row ? row.state + (row.directive ? ' · ' + row.directive.name + ' ' + row.directive.value : '') : 'unknown';
  }
  async function preview() {
    error = '';
    try {
      const { socialPreview } = await import('../../../workbench/social.js');
      const row = { ...page, url: page.documentUrl ?? result.url, metaDescription: page.description };
      if (social?.isConnected) socialPreview(social, { row, openGraph: row.openGraph, descriptionLimit: 300 });
    } catch (failure) { error = failure.message; }
  }
</script>

{#snippet policy(name, text, group)}
  <section><h4>{name} {t('· group')} {group ?? t('Unknown')}</h4><pre>{text ?? t('Unavailable')}</pre></section>
{/snippet}

{#snippet observation(title, value)}
  <details class="report-disclosure">
    <summary>{title}</summary>
    <pre>{JSON.stringify(value, null, 2)}</pre>
  </details>
{/snippet}

{#if !context.retained}
  <HistoryDisclosure {context}/>
  {#if safeAddress(result.url)}
    <details bind:this={rank}>{#if rank}<RankHistory root={rank} url={result.url}/>{/if}</details>
  {/if}
{/if}
{#if setup.length}
  <details class="report-disclosure">
    <summary>{t('Audit setup')}</summary>
    <SummaryFacts items={setup}/>
  </details>
{/if}
{#if simulation}
  <details class="report-disclosure">
    <summary>{t('Local robots.txt simulation')}</summary>
    <p>{simulation.discovered} {t('discovered URLs ·')} {simulation.newlyAllowed ?? t('Unknown')} {t('newly allowed ·')} {simulation.newlyBlocked ?? t('Unknown')} {t('newly blocked')}</p>
    {@render policy(t(simulation.originalTruncated ? 'Original (truncated)' : 'Original'), simulation.original, simulation.originalMatchedGroup)}
    {@render policy(t('Simulated'), simulation.simulated, simulation.simulatedMatchedGroup)}
    <ul>
      {#each simulation.examples as row}
        <li>{row.url} · {decision(row.original)} → {decision(row.simulated)}</li>
      {/each}
    </ul>
  </details>
{/if}
{#if settings}
  <details class="report-disclosure">
    <summary>{t('Recorded rule and CI settings')}</summary>
    <SummaryFacts items={settings}/>
  </details>
{/if}
{#if extras.crawl?.sitemapAudit}
  <SitemapAudit membership={extras.crawl.sitemapAudit} sitemap={result.coverage?.discovery?.sitemap}/>
{/if}
{#if extras.crawl?.diagnostics}
  <details class="report-disclosure">
    <summary>{t('Collection details')}</summary>
    <CollectionDetails evidence={extras.crawl.diagnostics}/>
  </details>
{/if}
{#if amp?.samples?.length}
  <details class="report-disclosure">
    <summary>{t('Official AMP validation')}</summary>
    <p>{t('Showing {shown} of {total} observations. These diagnostics do not affect scoring.', { shown: amp.samples.length, total: amp.total })}</p>
    {#each amp.samples as item}
      <details class="report-disclosure">
        <summary>{item.status} · {item.url}</summary>
        <SummaryFacts items={[
          [t('HTTP status'), item.httpStatus], [t('Validator revision'), item.validatorRevision],
          [t('Specification revision'), item.specFileRevision], [t('Total diagnostics'), item.totalDiagnostics],
        ]}/>
        {#each item.diagnostics ?? [] as diagnostic}
          <p>{diagnostic.severity} · {diagnostic.code} · {t('Line {line}, column {column}', { line: diagnostic.line, column: diagnostic.column })} · {diagnostic.message}</p>
        {/each}
      </details>
    {/each}
  </details>
{/if}
{#if extras.slashVariants}
  <details class="report-disclosure">
    <summary>{t('Trailing slash comparisons')}</summary>
    <div>
      {#each extras.slashVariants as pair}
        {@render observation(pair.withoutSlash.url + ' · ' + pair.state.replaceAll('-', ' '), pair)}
      {:else}{t('No eligible paths were observed.')}{/each}
    </div>
  </details>
{/if}
{#if skipped}
  <details class="report-disclosure">
    <summary>{t('Links excluded by selector')}</summary>
    <div>
      <p>{t('{count} matching links. These exclusions do not indicate broken links. Showing up to 25 examples.', { count: skipped.occurrences })}</p>
      {#if skipped.missingRenderedPages > 0}
        <p>{t('Partial count. Rendered HTML was unavailable for {count} pages.', { count: skipped.missingRenderedPages })}</p>
      {/if}
      <SummaryFacts items={skipped.examples.map(item => [item.selector, item.source + ' · ' + item.from + ' → ' + item.target])}/>
    </div>
  </details>
{/if}
{#if extras.missingRoutes?.length}
  <details class="report-disclosure">
    <summary>{t('Missing-page probes')}</summary>
    {#each extras.missingRoutes as item}
      {@render observation((item.prefix || 'Probe') + ' · ' + (item.assessment || item.state), item)}
    {/each}
  </details>
{/if}
{#if extras.robotsDiagnostics || extras.crawlerResponseComparison}
  <CrawlerDiagnostics robots={extras.robotsDiagnostics} comparison={extras.crawlerResponseComparison}/>
{/if}
{#if page?.openGraph}
  <details class="report-disclosure">
    <summary>{t('Open Graph markup')}</summary>
    <div class="stack" bind:this={social}>
      <p>{page.openGraph}</p>
      {#if page.socialMeta}<button class="button" type="button" onclick={preview}>{t('Preview & edit')}</button>{/if}
      {#if error}<p role="alert">{error}</p>{/if}
    </div>
  </details>
{/if}
{#if page?.customExtraction?.length}
  <details class="report-disclosure">
    <summary>{t('Custom extraction')}</summary>
    <ExtractionEvidence entries={page.customExtraction}/>
  </details>
{/if}
{#if extras.aeo?.state}<AnswerEvidence answer={extras.aeo}/>{/if}
{#if !context.retained && scope !== 'list' && context.id && !extras.fixValidation}
  <ScheduleCrawl audit={context.id}/>
{/if}
