<script>
  import { t } from '../../../workbench/locale.js';
  import SummaryFacts from './SummaryFacts.svelte';

  let { categories, classes, outcomes, explain, focus } = $props();
</script>

{#if categories}
  <section class="report-category-chart">
    <h3>{t('Rules by category')}</h3>
    <div class="category-key">
      <span>{categories.caption}</span><span>{t('Failed')}</span><span>{t('Warnings')}</span>
    </div>
    {#each categories.rows as { id, name, fail, warn }}
      <a href={'#report-findings?' + new URLSearchParams({ status: 'issues', category: id })}>
        <span>{name}</span>
        <span class="category-distribution" aria-hidden="true">
          <span data-tone="fail" style:width={100 * fail / categories.scale + '%'}></span>
          <span data-tone="warn" style:width={100 * warn / categories.scale + '%'}></span>
        </span>
        <strong>{fail}<span class="sr-only">{t(' failed')}</span></strong>
        <strong>{warn}<span class="sr-only">{t(warn === 1 ? ' warning' : ' warnings')}</span></strong>
      </a>
    {/each}
  </section>
{/if}
{#if classes}
  <section class="report-summary-block">
    <h3>{t('Checks by classification')}</h3>
    <SummaryFacts items={classes}/>
  </section>
{/if}
{#if outcomes}
  <section class="report-summary-block">
    <h3>{t('Recorded outcomes')}</h3>
    {#if explain}
      <p class="muted">{t('These counts show finding severity. Scoring uses the evidence verified for each criterion.')}</p>
    {/if}
    <SummaryFacts items={outcomes}/>
  </section>
{/if}
{#if focus.length}
  <section class="report-summary-block">
    <h3>{t('Focus areas')}</h3>
    <SummaryFacts items={focus}/>
  </section>
{/if}
