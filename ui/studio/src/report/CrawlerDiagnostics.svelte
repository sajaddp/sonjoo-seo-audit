<script>
  import { t } from '../../../workbench/locale.js';
  import SummaryFacts from './SummaryFacts.svelte';

  let { robots, comparison } = $props();
  const formatState = state => state?.replaceAll('-', ' ') ?? 'unavailable';

  function decision({ state, matchedGroup, directive }) {
    return [
      formatState(state), matchedGroup ? 'group ' + matchedGroup : 'no matching group',
      directive && 'line ' + directive.line + ' · ' + directive.name + ' ' + directive.value,
    ].filter(Boolean).join(' · ');
  }
  function response(sample) {
    return [
      formatState(sample?.state), sample?.challengeEvidence,
      (sample?.hops ?? []).map(hop => [hop.status, hop.url, hop.location && '→ ' + hop.location, hop.observedAt]
        .filter(Boolean).join(' ')).join(' · '),
      sample?.bodyState === 'unavailable' && 'response body unavailable',
    ].filter(Boolean).join(' · ');
  }
  function declarations(sample) {
    return sample?.indexDeclarations ? sample.indexDeclarations.join(', ') || 'None recorded' : 'Unavailable or incomplete';
  }
  function responses(sample) {
    return [
      ['Browser User-Agent', response(sample.browser)],
      ...sample.crawlers.map(({ crawler, userAgentMode, robots, observed, indexComparison, challengeScope,
        differentHttpPath, contentState, primaryTextChanges, recommendation }) => [
        userAgentMode === 'product-token-simulation' ? crawler + ' (product token)' : crawler,
        ['Robots policy: ' + formatState(robots.state), response(observed),
          indexComparison && 'Simulated indexing · ' + indexComparison,
          indexComparison && 'Visitor · ' + declarations(sample.browser),
          indexComparison && 'Crawler · ' + declarations(observed),
          challengeScope && 'Likely challenge · ' + formatState(challengeScope),
          differentHttpPath && 'Observed HTTP path differs',
          (primaryTextChanges?.addedBlocks || primaryTextChanges?.removedBlocks)
            && primaryTextChanges.addedBlocks + ' text blocks added, ' + primaryTextChanges.removedBlocks + ' removed',
          contentState && 'Initial HTML · ' + formatState(contentState),
          ...(primaryTextChanges?.removedExamples ?? []).map(text => 'Removed: ' + text),
          ...(primaryTextChanges?.addedExamples ?? []).map(text => 'Added: ' + text),
          recommendation].filter(Boolean).join(' · '),
      ]),
    ];
  }
</script>

<details class="report-disclosure">
  <summary>{t('Crawler diagnostics')}</summary>
  <div>
    {#if robots}
      <h3>{t('Robots.txt permissions')}</h3>
      <p>{t(robots.state === 'observed' ? 'These rules describe crawl permissions. They do not confirm a visit or indexing.'
        : 'Robots.txt policy could not be verified.')}</p>
      <dl class="report-small-facts">
        {#each robots.crawlerAccess ?? [] as { crawler, root, page, siteWideRestriction, recommendation }}
          <div>
            <dt>{crawler}</dt>
            <dd>
              <div>{t('Site root')} · {decision(root)}</div>
              <div>{t('Audited URL')} · {decision(page)}</div>
              {siteWideRestriction ? 'Site-wide block. ' : page.state === 'disallowed' ? 'Path blocked. ' : ''}{recommendation}
            </dd>
          </div>
        {/each}
        {#each robots.notes ?? [] as note}
          <div><dt>{t('Line')} {note.line} · {note.directive}</dt><dd>{note.interpretation} {note.recommendation}</dd></div>
        {/each}
      </dl>
    {/if}
    {#if comparison}
      <h3>{t('Simulated crawler responses')}</h3>
      <p>{t('These requests change the User-Agent header. They describe responses from this audit and do not verify how a real crawler fetched or indexed a page.')}</p>
      {#if comparison.skippedReason}<p>{t('Some or all probes were skipped ·')} {formatState(comparison.skippedReason)}</p>{/if}
      {#each comparison.pages ?? [] as sample}
        <h4>{sample.url}</h4>
        {#if sample.state !== 'complete'}<p>{formatState(sample.state)}</p>{/if}
        {#if sample.browser}<SummaryFacts items={responses(sample)}/>{/if}
      {/each}
    {/if}
  </div>
</details>
