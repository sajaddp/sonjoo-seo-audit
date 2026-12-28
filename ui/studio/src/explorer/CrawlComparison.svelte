<script>
  import { t } from '../../../workbench/locale.js';
  import { urlDetailHref, reportHref, indexabilityNames, safeAddress } from '../../../workbench/core.js';
  import { items, crawlFields, display } from './comparison.js';
  import { quantity } from './coverage.js';
  import Icon from '../Icon.svelte';
  import DataTable from '../start/DataTable.svelte';
  import EvidenceDisclosure from './EvidenceDisclosure.svelte';
  import MeasurementDifferences from './MeasurementDifferences.svelte';
  import PagedTable from './PagedTable.svelte';
  import ComparisonTable from './ComparisonTable.svelte';
  import ContentEvidence from './ContentEvidence.svelte';

  let { data, params, context } = $props();
  const baseline = $derived(reportHref(params.get('against')));
  const groups = $derived([
    ['Changed URLs', items(data.changed)], ['Added URLs', items(data.added)], ['Removed URLs', items(data.removed)],
  ]);
  const firstPopulated = $derived(groups.findIndex(([, rows]) => rows.length));
  const panels = [];
  const query = $derived.by(() => {
    const value = new URLSearchParams(params);
    value.set('view', 'content');
    return value;
  });
  const controls = [
    ['contentFilter', 'Content filter', {
      '': 'All matched URLs', gained: 'Words gained', lost: 'Words lost', unmeasured: 'Missing word count',
      text: 'Body text changed', incomplete: 'No comparable body text', schema: 'JSON-LD changed', unverified: 'Unverified JSON-LD',
    }],
    ['contentSort', 'Order pages by', { url: 'URL', gain: 'Most words gained', loss: 'Most words lost', text: 'Largest text change' }],
  ];
  const schema = { changed: 'Changed', unchanged: 'Unchanged', unverified: 'Unverified' };
  const text = { unchanged: 'Unchanged', incomplete: 'Partial', missing: 'Not recorded', incompatible: 'Different extraction methods' };
  const percent = value => value !== 0 && Math.abs(value) < 0.1
    ? (value < 0 ? '−' : '') + '<0.1%' : quantity(Math.round(value * 10) / 10) + '%';

  function words({ wordDelta, wordPercent }) {
    if (!Number.isFinite(wordDelta)) return t('Unavailable');
    return (wordDelta > 0 ? '+' : '') + quantity(wordDelta) + (wordPercent == null ? '' : ' (' + percent(wordPercent) + ')');
  }

  function segment({ members, population }) {
    return t('{members} of {population}', { members: quantity(members), population: quantity(population) });
  }
</script>

{#snippet address(value)}
  {const href = $derived(safeAddress(value))}
  {#if !value}—
  {:else if href}<a class="investigation-address" {href} target="_blank" rel="noopener noreferrer">{value}</a>
  {:else}<span class="investigation-address">{value}</span>{/if}
{/snippet}

{#snippet link(url, previous = false)}
  <a class="investigation-address" href={(previous ? baseline : '') + urlDetailHref(url)}>{url}</a>
{/snippet}

{#snippet changedUrl(row)}
  {const fields = $derived(Object.entries(row.fields ?? {}).filter(([key]) => key !== 'inlinks'))}
  <div class="investigation-changed-url">
    {@render link(row.url)}
    {#if row.baselineUrl}<p>{t('Baseline')} · {@render link(row.baselineUrl, true)}</p>{/if}
    {#if row.incomplete}<p>{t('Measurement missing on one or both sides. Changes are unconfirmed.')}</p>{/if}
    {#if fields.length}
      <DataTable label={t('Changed URL properties')} headers={['Property', 'Previous', 'Current']}>
        {#each fields as [key, { before, after }]}
          <tr>
            <td>{t(crawlFields[key] ?? key)}</td>
            {#each [before, after] as value}
              <td>
                {#if key === 'indexability'}{indexabilityNames[value] ?? display(value)}
                {:else if key === 'finalUrl' || key === 'canonical'}{@render address(value)}
                {:else}{display(value)}{/if}
              </td>
            {/each}
          </tr>
        {/each}
      </DataTable>
    {/if}
    {#if row.fields?.inlinks}
      <div class="investigation-inlink-change">
        {#each [['Previous inlinks', 'before'], ['Current inlinks', 'after']] as [label, side]}
          {const links = $derived(items(row.fields.inlinks[side]))}
          <EvidenceDisclosure label={t(label)} detail={false} size={links.length}>
            <PagedTable label={t(label)} rows={links} headers={['Source URL', 'Anchor text', 'Type']}>
              {#snippet children(item)}
                <td>{@render address(item.sourceUrl)}</td><td>{item.anchor || '—'}</td><td>{item.linkType}</td>
              {/snippet}
            </PagedTable>
          </EvidenceDisclosure>
        {/each}
      </div>
    {/if}
  </div>
{/snippet}

<div class="investigation-stack">
  <div class="comparison-totals">
    {#each groups as [label, rows], index}
      {#if rows.length}
        <button type="button" onclick={() => panels[index].reveal()}>
          <span>{t(label)}</span><strong>{quantity(rows.length)}</strong><Icon name="chevronDown" size={15}/>
        </button>
      {:else}
        <div><span>{t(label)}</span><strong>{quantity(0)}</strong></div>
      {/if}
    {/each}
  </div>
  {#if data.coverage?.after?.segment}
    <p class="muted">
      {t('Matching URLs (baseline → current)')} · {segment(data.coverage.before.segment)} → {segment(data.coverage.after.segment)}.
      {t('Membership is evaluated separately in each crawl.')}
    </p>
  {/if}
  {#if data.mapping}
    <p class="muted">
      {t('Only saved URLs are compared. Added and removed mean unmatched after mapping. Missing observations cannot confirm a regression.')}
      {t(data.comparable ? 'Mapped scope and recorded settings agree.' : 'Scope or scoring settings differ or are unknown. Treat differences as observations.')}
    </p>
  {/if}
  {#if data.stagingExposure?.length}
    <EvidenceDisclosure label={t('Staging exposure · baseline as staging')} detail={false}>
      <p>{t('Potential risk at 85% or higher text similarity. Requires captured text on both sites. Search indexing is unverified.')}</p>
      <PagedTable label={t('Mapped staging exposure')} rows={data.stagingExposure}
        headers={['Staging', 'Production', 'Assessment', 'Similarity', 'HTTP', 'Final URL', 'Canonical', 'Directives']}>
        {#snippet children(item)}
          <td>{item.baseline}</td><td>{item.current}</td><td>{item.state}</td>
          <td>{item.similarity == null ? t('Unknown') : item.similarity.toFixed(1) + '%'}</td>
          <td>{item.evidence.status}</td><td>{item.evidence.finalUrl}</td><td>{item.evidence.canonical}</td>
          <td>{item.evidence.directives?.join(', ')}</td>
        {/snippet}
      </PagedTable>
    </EvidenceDisclosure>
  {/if}
  {#if data.ambiguous?.length}
    <EvidenceDisclosure label={t('Ambiguous baseline URLs')} detail={false} size={data.ambiguous.length}>
      <PagedTable label={t('Ambiguous baseline URLs')} rows={data.ambiguous} headers={['URL']}>
        {#snippet children(url)}<td>{@render link(url, true)}</td>{/snippet}
      </PagedTable>
    </EvidenceDisclosure>
  {/if}
  <EvidenceDisclosure label={t('Content changes by URL')} detail={false}>
    <ComparisonTable label={t('Matched page content')} endpoint={context.base + '/crawl'} {query} {controls}
      help="Words count main content. Text change estimates the share of unmatched adjacent tokens in the body. Enable “Save text for content analysis” in both crawls to compare body text and JSON-LD."
      headers={['Page', 'Previous words', 'Current words', 'Difference', 'Body text', 'JSON-LD', 'Evidence']}>
      {#snippet children(row, inspect)}
        <td>
          <div class="investigation-rule">
            {@render link(row.url)}
            {#if row.url !== row.baselineUrl}{@render link(row.baselineUrl, true)}{/if}
          </div>
        </td>
        <td>{quantity(row.before?.words)}</td>
        <td>{quantity(row.after?.words)}</td>
        <td>
          <div>
            {words(row)}
            {#if row.wordDelta != null && row.wordScope !== 'same'}
              <p class="muted">{t(row.wordScope === 'different' ? 'Different counting methods' : 'Counting method unknown')}</p>
            {/if}
          </div>
        </td>
        <td>
          {#if row.textState === 'changed'}{row.textPercent ? t('{percent} changed', { percent: percent(row.textPercent) }) : t('Changed')}
          {:else}{t(text[row.textState])}{/if}
        </td>
        <td>{t(schema[row.schemaState])}</td>
        <td>
          <button type="button" aria-label={t('Review content for {url}', { url: row.url })}
            onclick={event => inspect(row, event.currentTarget)}>{t('Review')}</button>
        </td>
      {/snippet}
      {#snippet review(row, returnTo)}<ContentEvidence {row} {returnTo}/>{/snippet}
    </ComparisonTable>
  </EvidenceDisclosure>
  {#if data.scopeChanged}
    <p class="investigation-notice">{t('Crawl scope differs. Added and removed URLs can reflect what each crawl covered.')}</p>
  {/if}
  <div class="comparison-breakdown">
    <div class="investigation-findings">
      {#each groups as [label, rows], index}
        <EvidenceDisclosure label={t(label)} size={rows.length} expanded={index === firstPopulated} detail={false} bind:this={panels[index]}>
          <PagedTable label={t(label)} {rows} headers={[index === 0 ? 'URL and recorded differences' : 'URL']}>
            {#snippet children(row)}
              <td>
                {#if index === 0}{@render changedUrl(row)}
                {:else}{@render link(row, index === 2)}{/if}
              </td>
            {/snippet}
          </PagedTable>
        </EvidenceDisclosure>
      {/each}
    </div>
    <div class="investigation-findings">
      <DataTable headers={['Crawl coverage', 'Previous', 'Current']} label={t('Crawl coverage comparison')}>
        {#each [['Pages checked', 'measured'], ['Pages attempted', 'attempted'], ['Not fetched', 'notFetched']] as [label, key]}
          <tr><td>{t(label)}</td><td>{quantity(data.coverage?.before?.[key])}</td><td>{quantity(data.coverage?.after?.[key])}</td></tr>
        {/each}
      </DataTable>
      <MeasurementDifferences settings={data.settings}/>
    </div>
  </div>
</div>
