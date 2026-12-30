<script>
  import { onMount, untrack } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { crawlReachability, recordedCrawlDepth, safeAddress, siteArchitectureHref } from '../../../workbench/core.js';
  import TargetEditor from '../library/TargetEditor.svelte';
  import Crux from '../library/Crux.svelte';
  import MarkupEditor from '../library/MarkupEditor.svelte';
  import Snippet from '../library/Snippet.svelte';
  import { download } from '../../../workbench/tools.js';
  import ExtractionEvidence from '../report/ExtractionEvidence.svelte';
  import { canonicalStates, discoveryMeasurements, discoveryNames } from '../../../workbench/inventory.js';
  import { count, decimals, measurement, observation, sectionMessage, time } from '../../../workbench/url-detail.js';
  import DataTable from '../start/DataTable.svelte';
  import Disclosure from './EvidenceDisclosure.svelte';
  import EvidencePage from './EvidencePage.svelte';
  import UrlStatus from './UrlStatus.svelte';
  import UrlIssues from './UrlIssues.svelte';
  import UrlCaptures from './UrlCaptures.svelte';
  import ValidationAction from './ValidationAction.svelte';

  // Each selection mounts one immutable snapshot. The route owns the abort signal for all page reads.
  let { payload, options } = $props();
  const { evidence } = untrack(() => payload);
  const { context, coverage, reason, topic, indexFilter, from } = untrack(() => options);
  const response = evidence?.response;
  const row = untrack(() => ({
    ...payload.row,
    status: payload.row.status ?? response?.redirects?.[0]?.status,
    indexability: response?.redirectLoop ? 'redirect-loop' : payload.row.indexability,
  }));
  const links = topic === 'links' || from?.startsWith('site-architecture');
  const indexing = topic === 'index' || (!topic && indexFilter);
  const canonical = ['Canonical URL', row.canonicalState === 'missing' ? t('Missing') : row.canonical, row.canonicalState === 'missing' ? null : 'link'];
  const robots = ['Robots directives', Array.isArray(row.robotsDirectives) ? row.robotsDirectives.join(', ') || t('None observed') : null];
  const open = safeAddress(row.url);
  const documentSource = evidence?.documentSourceUrl;
  const markupState = row.measurement && row.measurement !== 'measured' && row.h1Count == null ? 'unmeasured' : 'unavailable';
  const browserState = row.rendered || evidence?.resources?.observed || documentSource ? 'unavailable'
    : evidence || markupState === 'unmeasured' || row.rendered === false ? 'unmeasured' : 'unavailable';
  const schemas = evidence?.structuredData;
  const topics = row.topics;
  const prefs = evidence?.bingPreferences;
  const lab = evidence?.performance ?? {};
  const milestones = [['Time to First Byte', lab.ttfbMs], ['First Contentful Paint', lab.fcpMs], ['Largest Contentful Paint', lab.lcpMs ?? row.lcpMs]];
  const measured = milestones.map(([, value]) => value).filter(Number.isFinite);
  const scale = measured.length > 1 ? Math.max(...measured) : 0;
  const performance = [
    ...milestones.map(([label, value]) => [label, time(value), 'time', value]),
    ['Cumulative Layout Shift', Number.isFinite(lab.cls ?? row.cls) ? decimals.format(lab.cls ?? row.cls) : null],
    ['Interaction to Next Paint', lab.inpSynthetic && Number.isFinite(lab.inpMs) ? time(lab.inpMs) + ' ' + t('(synthetic interaction)') : time(lab.inpMs ?? row.inpMs)],
    ['Total Blocking Time', time(lab.tbtMs)],
    ['LCP resource', lab.lcpResourceUrl, 'link', lab.lcpResourceQueryRedacted],
    ['LCP candidate type', lab.lcpCandidateType],
  ];
  let title, root, advanced, selection;
  let targets = $state.raw([]);
  let copied = $state('');
  let diagnostics = $state.raw(null);
  let error = $state('');
  let reading = 0;

  onMount(() => {
    targets = [root.querySelector('#crawl-url-findings-title'), ...advanced.querySelectorAll('summary')];
  });

  async function copy() {
    try {
      await navigator.clipboard.writeText(row.url);
      copied = t('Copied');
    } catch {
      if (!title?.isConnected) return;
      const range = document.createRange();
      range.selectNodeContents(title);
      const selection = getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      copied = t('Copy the selected link manually.');
    }
  }

  function jump(event) {
    event.preventDefault();
    const target = targets[selection.selectedIndex];
    if (!target) return;
    if (target.matches('summary')) target.parentElement.open = true;
    target.focus({ preventScroll: true });
    target.scrollIntoView({ block: 'start' });
  }

  async function readMobile(file) {
    const turn = ++reading;
    diagnostics = null;
    error = '';
    if (!file) return;
    try {
      if (file.size > 10 * 1024 * 1024) throw Error(t('Choose a report up to 10 MiB.'));
      const report = JSON.parse(await file.text());
      if (turn !== reading) return;
      const lab = report.lighthouseResult ?? report;
      if (!lab.lighthouseVersion || lab.configSettings?.formFactor !== 'mobile' || lab.runtimeError ||
          ![row.url, row.finalUrl].filter(Boolean).includes(lab.finalDisplayedUrl ?? lab.finalUrl)) {
        throw Error(t('Choose a completed Lighthouse mobile report for this URL.'));
      }
      const values = ['viewport-insight', 'target-size', 'meta-viewport'].flatMap(id => {
        const audit = lab.audits?.[id];
        return audit?.scoreDisplayMode === 'binary' && [0, 1].includes(audit.score)
          ? [[id, t(audit.score ? 'Pass' : 'Review')]] : [];
      });
      diagnostics = { values, version: lab.lighthouseVersion, date: lab.fetchTime ?? t('time unavailable') };
    } catch (failure) { if (turn === reading) error = failure.message; }
  }
</script>

{#snippet address(value, redacted = false)}
  {const href = $derived(!redacted && safeAddress(value))}
  {#if !value}—
  {:else if redacted}
    <span class="url-detail-redacted"><span class="investigation-address">{value}</span><small class="muted">{t('Query withheld')}</small></span>
  {:else if href}
    <a class="investigation-address" {href} target="_blank" rel="noopener noreferrer">{value}</a>
  {:else}
    <span class="investigation-address">{value}</span>
  {/if}
{/snippet}

{#snippet facts(entries, style = 'url-detail-facts-bordered')}
  <dl class="url-detail-facts {style}">
    {#each entries as [label, value, kind, extra]}
      <div>
        <dt>{t(label)}</dt>
        <dd dir="auto">
          {#if kind === 'index'}<UrlStatus {row} http={false}/>
          {:else if value == null || (kind === 'link' && !value)}<span class="url-detail-unavailable">{t('Unavailable')}</span>
          {:else if kind === 'link'}{@render address(value, extra)}
          {:else if kind === 'time' && scale}
            <span class="url-timing"><span class="bucket-track" aria-hidden="true"><span class="bucket-line" style:width={100 * extra / scale + '%'}></span></span>{value}</span>
          {:else}{value}{/if}
        </dd>
      </div>
    {/each}
  </dl>
{/snippet}

{#snippet recorded(data, label, headers, empty, renderRow)}
  {#if data && !data.state}
    {const entries = $derived(data.items ?? [])}
    {const load = $derived((offset, limit) => ({ state: 'measured', total: entries.length, items: entries.slice(offset, offset + limit) }))}
    <EvidencePage initial={load(0, 25)} {label} {empty} {load}>
      {#snippet children(values)}
        <DataTable {label} {headers}>
          {#each values as value}<tr>{@render renderRow(value)}</tr>{/each}
        </DataTable>
      {/snippet}
    </EvidencePage>
    {#if data.truncated}
      <p class="url-detail-note">{#if Number.isFinite(data.total)}
        {t(data.totalIsLowerBound ? 'This report retains {count} of at least {total} recorded entries.' : 'This report retains {count} of {total} recorded entries.', { count: count(entries.length), total: count(data.total) })}
      {:else}
        {t('This report retains {count} recorded entries.', { count: count(entries.length) })}
      {/if}</p>
    {/if}
  {:else}
    <p class="url-detail-note">{sectionMessage(observation(data), empty)}</p>
  {/if}
{/snippet}

<section class="url-detail" aria-labelledby="crawl-url-title" bind:this={root}>
  <header class="url-detail-header">
    {#if row.title}<strong class="url-detail-name" dir="auto">{row.title}</strong>{/if}
    <h2 id="crawl-url-title" tabindex="-1" dir="ltr" bind:this={title}>{row.url}</h2>
    <div class="url-detail-meta">
      <UrlStatus {row}/>
      {#if Number.isFinite(row.responseTimeMs)}<span title={t('Response time')} dir="ltr">{time(row.responseTimeMs)}</span>{/if}
      <button type="button" onclick={copy}>{t('Copy URL')}</button>
      {#if context?.architectureAvailable}<a class="url-detail-inspect" href={siteArchitectureHref({ url: row.url })}>{t('View in Site Architecture')}</a>{/if}
      {#if open}<a class="url-detail-inspect" href={open} target="_blank" rel="noopener noreferrer">{t('Open URL')}</a>{/if}
    </div>
    <span role="status">{copied}</span>
  </header>
  {#if reason}<p data-analysis><strong><bdi>{reason}</bdi></strong></p>{/if}
  {#if links}
    {const incoming = $derived(observation(payload.inlinks))}
    {@render facts([
      ['Shortest observed link distance', count(row.linkDistance)],
      ['Recorded URLs linking in', count(row.inlinkCount)],
      ['Internal link score', Number.isFinite(row.linkScore) ? decimals.format(row.linkScore) : null],
    ])}
    {#if incoming.items?.length}
      <p class="url-detail-note">{t('Example referring page')} · {@render address(incoming.items[0].sourceUrl)}</p>
    {/if}
    {#if row.linkDistance > 3 && row.indexability === 'indexable'}
      <p>{t('If this page is important, link to it from a relevant page closer to the starting URL.')}</p>
    {/if}
  {/if}
  {#if indexing}
    {@render facts([['Indexability', null, 'index'], canonical, robots])}
  {/if}
  {#if row.orphanCandidate === null}
    <p class="investigation-notice">{t('Incomplete link coverage')}</p>
  {:else if row.orphanCandidate}
    <p class="investigation-notice">{t('Orphan candidate. No inlinks were recorded from the checked pages.')}
      {#if Number.isFinite(coverage?.measured)}{t(' Pages checked: {count}.', { count: count(coverage.measured) })}{/if}
    </p>
  {/if}
  {#if row.error}<p class="investigation-notice investigation-problem">{t('Fetch error: ')}{row.error}</p>{/if}
  {#if documentSource}
    <div class="investigation-notice">{t('The document was captured by following a redirect. ')}
      <a class="url-detail-inspect" href={options.urlHref(documentSource)} data-related-url={documentSource}>{t('Inspect the redirect source')}</a>
    </div>
  {/if}
  <div class="url-detail-tools">
    <form class="url-evidence-jump" onsubmit={jump}>
      <select aria-label={t('URL evidence section')} bind:this={selection}>
        {#each targets as target}<option>{target.firstElementChild?.textContent ?? target.textContent}</option>{/each}
      </select>
      <button type="submit">{t('Jump to section')}</button>
    </form>
    {#if context && payload.findings?.total > 0}
      <ValidationAction {context} selection={{ url: row.url }} label={t('Re-audit this URL')}/>
    {/if}
  </div>
  <UrlIssues section={observation(payload.findings)} {row} {options}/>
  {@render facts([
    ...(!row.title ? [['Title', measurement(row.title)]] : []), ['Meta description', measurement(row.metaDescription)],
    ['Final URL', row.finalUrl === row.url ? t('Same as requested') : row.finalUrl, row.finalUrl === row.url ? null : 'link'],
    ...(!indexing ? [canonical] : []),
    ['Discovery source', row.sources?.map(value => discoveryNames[value] ?? value).join(', ') || null],
    ...(!links ? [['Shortest observed link distance', count(row.linkDistance)], ['Recorded URLs linking in', count(row.inlinkCount)]] : []),
    ['Crawl scheduling depth', count(recordedCrawlDepth(row))],
    ['Link reachability', crawlReachability[row.reachability] ?? (row.orphanCandidate ? crawlReachability['orphan-candidate'] : crawlReachability.unknown)],
    ['Discovery measurement', discoveryMeasurements[row.measurement] ?? row.measurement],
  ], 'url-detail-summary')}
  <Disclosure label={t('Search result preview')}>
    <Snippet {row}/>
  </Disclosure>
  <TargetEditor {row} {context}/>
  <Crux address={row.url}/>

  <div class="url-detail-sections" bind:this={advanced}>
    {#if prefs}
      <Disclosure label={t('Bing AI preferences')}>
        {@render facts([['Training', prefs.training], ['Grounding', prefs.grounding],
          ['robots.txt · __usage_ai-training', prefs.siteTraining],
          ...prefs.declarations.map(d => [d.source + ' · ' + d.agent, d.name + ' · ' + d.value])], '')}
        <p>{t('Page settings override site training. Grounding is page-only. DisallowExtended limits grounding to Microsoft experiences. Preferences do not prove usage or affect search eligibility.')}</p>
        <a href="https://www.bing.com/webmasters/help/new-ai-preferences-2t1cc16d" rel="noreferrer" target="_blank">{t('Bing transition · enforcement from Feb 1, 2027 · NoCache and NoArchive transition Mar 1 · temporary preferences expire Sep 30')}</a>
      </Disclosure>
    {/if}
    <Disclosure label={t('HTTP response and redirects')}>
      <div class="url-detail-subsections">
        {@render facts([['Initial HTTP status', row.status], ['Final HTTP status', row.finalStatus], ['Content type', row.contentType],
          ['Response time', time(row.responseTimeMs)], ['Redirect hops', count(row.redirectCount)], ['robots.txt HTTP status', response?.robotsStatus]])}
        {#if response?.redirectLoop}<p class="investigation-notice investigation-problem">{t('A redirect loop was recorded.')}</p>{/if}
        <section class="url-detail-subsection">
          <h3>{t('Redirect chain')}</h3>
          {#if response?.redirects?.length}
            <DataTable label={t('Redirect chain')} headers={['URL', 'HTTP status']}>
              {#each response.redirects as hop}<tr><td>{@render address(hop.url, hop.queryRedacted)}</td><td>{hop.status ?? '—'}</td></tr>{/each}
            </DataTable>
          {:else}
            <p class="url-detail-note">{t(response?.redirects || row.redirectCount === 0 ? 'No redirects were recorded.' : 'Redirect evidence is unavailable in this report.')}</p>
          {/if}
          {#if response?.redirectsTruncated}<p class="url-detail-note">{t('The stored redirect chain is partial.')}</p>{/if}
        </section>
        <section class="url-detail-subsection">
          <h3>{t('Response headers')}</h3>
          {#if response?.headers?.length}
            <DataTable label={t('Response headers')} headers={['Header', 'Value']}>
              {#each response.headers as header}<tr><td>{header.name}</td><td>{header.value}</td></tr>{/each}
            </DataTable>
          {:else}
            <p class="url-detail-note">{t(response?.headers ? 'No response headers were recorded for display.' : 'Response headers are unavailable in this report.')}</p>
          {/if}
          {#if response?.headersTruncated}<p class="url-detail-note">{t('Some recorded headers could not be retained.')}</p>{/if}
        </section>
      </div>
    </Disclosure>
    <Disclosure label={t('Indexability and directives')}>
      {@render facts([
        ['Indexability', null, 'index'], ['Canonical status', canonicalStates[row.canonicalState]],
        ...(row.canonicalEvidence?.sources || []).map(s => [s.source + ' canonical', (s.destination || t('Invalid')) + (s.queryRedacted ? t(' (query hidden)') : '')]),
        robots,
        ...(coverage?.mobilePageLimit ? [['Mobile layout', row.mobileLayout ?
          'Viewport ' + row.mobileLayout.viewportWidth + ' px · document ' + row.mobileLayout.documentWidth + ' px' :
          t('Not measured')]] : []),
        ['Rendered HTML', row.rendered ? t('Captured') : browserState === 'unmeasured' ? t('Unmeasured') : null],
      ])}
    </Disclosure>
    <Disclosure label={t('Headings')} size={evidence?.headings?.total}>
      <div class="url-detail-subsections">
        {#if evidence?.headings?.items}<p class="url-detail-note">{t('Recorded from the original HTML.')}</p>{/if}
        {@render facts([['First H1', measurement(row.h1)], ['H1 count', count(row.h1Count)], ['Word count', count(row.wordCount)]])}
        {#snippet heading(item)}<td>{item.level ? 'H' + item.level : '—'}</td><td>{measurement(item.text) ?? '—'}</td>{/snippet}
        {@render recorded(evidence?.headings ?? { state: markupState }, t('Headings'), ['Level', 'Heading'], t('No headings were recorded.'), heading)}
      </div>
    </Disclosure>
    <Disclosure label={t('Keyphrases')}>
      {#if !topics}<p>{t('No ranked text sample. Enable text analysis on a new crawl.')}</p>
      {:else}
        <div class="stack">
          <p>{topics.state} · {topics.language || t('unknown language')} · {topics.words ?? 0} {t('words')}{topics.limited ? t(' · limited') : ''}.
            {t('Main content, excluding navigation. First 16 KiB or 2,048 words. Importance = frequency × phrase length. Top 10 non-overlapping suggestions, independent of targets and scores.')}</p>
          {#each topics.results ?? [] as item}
            <p dir="auto"><strong>{item.phrase}</strong> · {item.frequency} {t('occurrences')} · {t('importance')} {item.importance}<br/>{item.excerpt}</p>
          {/each}
          {#if topics.results?.length}<button type="button" onclick={() => download('keyphrases.json', JSON.stringify(topics, null, 2))}>{t('Export keyphrases')}</button>{/if}
        </div>
      {/if}
    </Disclosure>
    <Disclosure label={t('JSON-LD editor')}><MarkupEditor {row} {evidence}/></Disclosure>
    <Disclosure label={t('Structured data')}>
      {#if !schemas}<p class="url-detail-note">{sectionMessage({ state: markupState })}</p>
      {:else}
        <div class="url-detail-subsections">
          <p class="url-detail-note">{t('Recorded from the original HTML.')}</p>
          {@render facts([
            ['JSON-LD scripts', count(schemas.jsonLdScripts)], ['Parsed JSON-LD scripts', count(schemas.validJsonLdScripts)],
            ['Invalid JSON-LD scripts', count(schemas.invalidJsonLdScripts)], ['Unchecked JSON-LD scripts', count(schemas.unmeasuredJsonLdScripts)],
            ['Schema types', Array.isArray(schemas.types) ? schemas.types.join(', ') || t('None found') : null],
            ['Microdata items', count(schemas.microdataItems)], ['RDFa items', count(schemas.rdfaItems)],
          ])}
          {#each schemas.localization ?? [] as check}
            <p>{check.entity} · {check.property} · {check.state}
              {#if check.expected} · {t('Observed')} {check.observed} · {t('Expected')} {check.expected}{/if}
              {#if check.queryRedacted} · {t('Query hidden')}{/if}
            </p>
          {/each}
          {#if schemas.typesTruncated}<p class="url-detail-note">{t('The report retains a partial list of schema types.')}</p>{/if}
        </div>
      {/if}
    </Disclosure>
    {#if row.customExtraction?.length}
      <Disclosure label={t('Custom extraction')} size={row.customExtraction.length}>
        <ExtractionEvidence entries={row.customExtraction}/>
      </Disclosure>
    {/if}
    <div id="crawl-url-links" class="url-detail-sections">
      {#each ['inlinks', 'outlinks'] as kind}
        {const incoming = $derived(kind === 'inlinks')}
        {const label = $derived(t(incoming ? 'Internal inlinks' : 'Internal outlinks'))}
        {const section = $derived(observation(payload[kind]))}
        <Disclosure {label} size={section.state === 'measured' ? section.total : undefined} expanded={!!section.items?.length}>
          {#if !incoming && row.internalOutlinkCount != null && section.total !== row.internalOutlinkCount}
            <p class="url-detail-note">{t('Distinct internal destinations in the inventory: {count}.', { count: count(row.internalOutlinkCount) })}</p>
          {/if}
          <EvidencePage initial={section} {label} empty={t('No links were recorded.')} load={(offset, limit) => options.loadSection(kind, offset, limit)}>
            {#snippet children(values)}
              <DataTable {label} headers={[incoming ? 'Source URL' : 'Target URL', 'Anchor text', 'Type']}>
                {#each values as link}
                  {const value = $derived(incoming ? link.sourceUrl : link.targetUrl)}
                  {const known = $derived(incoming ? link.sourceKnown : link.targetKnown)}
                  <tr>
                    <td><div class="url-detail-link-cell">
                      {@render address(value)}
                      {#if known === true && value}
                        <a class="url-detail-inspect" href={options.urlHref(value)} data-related-url={value} aria-label={t('Inspect URL') + ' ' + value}>{t('Inspect URL')}</a>
                      {/if}
                    </div></td>
                    <td>{link.anchor || '—'}</td>
                    <td>{link.linkType ?? '—'}{link.source === 'javascript' ? ' (JavaScript)' : ''}</td>
                  </tr>
                {/each}
              </DataTable>
            {/snippet}
          </EvidencePage>
        </Disclosure>
      {/each}
      <Disclosure label={t('External links')} size={evidence?.externalLinks?.total}>
        {#if Number.isFinite(row.externalOutlinkCount)}
          <p class="url-detail-note">{t('Distinct external destinations in the original HTML: {count}.', { count: count(row.externalOutlinkCount) })}</p>
        {/if}
        {#snippet external(item)}
          <td>{@render address(item.url, item.queryRedacted)}</td><td>{item.anchor || '—'}</td><td>{t(item.nofollow ? 'Nofollow' : 'Follow')}</td>
        {/snippet}
        {@render recorded(evidence?.externalLinks ?? { state: markupState }, t('External links'), ['Target URL', 'Anchor text', 'Type'], t('No external links were recorded.'), external)}
      </Disclosure>
    </div>
    {#if coverage?.privateCaptures && context?.base?.startsWith('/api/audits/')}
      <Disclosure label={t('Private captures')}><UrlCaptures base={context.base} url={row.url}/></Disclosure>
    {/if}
    <Disclosure label={t('Mobile lab diagnostics')}>
      <p>{t('Local lab evidence only. No upload, field data or usability guarantee.')}</p>
      <label>{t('Open a mobile Lighthouse or PageSpeed Insights JSON report')}<input type="file" accept=".json" onchange={event => readMobile(event.currentTarget.files[0])}/></label>
      <div role="status">
        {#if diagnostics}
          <p>Lighthouse {diagnostics.version} · {diagnostics.date}</p>
          {#if diagnostics.values.length}{@render facts(diagnostics.values, '')}{:else}{t('No applicable mobile diagnostics recorded.')}{/if}
        {:else}{error}{/if}
      </div>
    </Disclosure>
    <Disclosure label={t('Page resources')}>
      <div class="url-detail-subsections">
        <section class="url-detail-subsection">
          <h3>{t('Declared in page markup')}</h3>
          {#snippet declared(item)}<td>{@render address(item.url, item.queryRedacted)}</td><td>{item.type ?? '—'}</td>{/snippet}
          {@render recorded(evidence?.resources?.declared ?? { state: markupState }, t('Declared resources'), ['Resource', 'Type'],
            t('No resources were declared in the recorded markup.'), declared)}
        </section>
        <section class="url-detail-subsection">
          <h3>{t('Observed by Chromium')}</h3>
          {#snippet observed(item)}
            <td>{@render address(item.url, item.queryRedacted)}</td><td>{item.type ?? '—'}</td>
            <td>{item.status ?? (item.failed ? t('Request failed') : '—')}</td><td>{Number.isFinite(item.sizeBytes) ? count(item.sizeBytes) + ' B' : '—'}</td>
            <td>{item.contentType ?? '—'}</td><td>{item.expectedType ?? '—'}</td><td>{item.mimeAssessment ?? '—'}</td><td>{item.requestedUrl ?? '—'}</td>
          {/snippet}
          {@render recorded(evidence?.resources?.observed ?? { state: browserState }, t('Observed resources'),
            ['Resource', 'Type', 'HTTP status', 'Content-Length', 'Content type', 'Expected', 'Assessment', 'Before redirect'],
            t('No resource requests were recorded.'), observed)}
        </section>
      </div>
    </Disclosure>
    <Disclosure label={t('Performance')}>
      {#if performance.some(([, value]) => value != null)}
        <div class="url-detail-subsections">
          <p class="url-detail-note">{t('Lab measurements from the recorded browser run.')}</p>
          {@render facts(performance, 'url-detail-metrics')}
        </div>
      {:else}
        <p class="url-detail-note">{t(browserState === 'unmeasured' ? 'Browser performance was not measured for this URL.' : 'Performance metrics are unavailable in this report.')}</p>
      {/if}
    </Disclosure>
  </div>
</section>
