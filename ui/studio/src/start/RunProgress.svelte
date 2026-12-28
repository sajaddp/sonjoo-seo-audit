<script lang="ts">
  import { t } from '../../../workbench/locale.js';
  import { icon } from '../../../workbench/core.js';

  interface Progress {
    status: string;
    args?: { crawl?: boolean };
    url?: string;
    activity?: string;
    phase?: string;
    pages?: { completed?: number; total?: number; currentUrl?: string };
    crawl?: { crawled?: number; discovered?: number; currentUrl?: string };
    diagnostics?: { httpStatus?: number };
    lastCheckedCategory?: string;
  }

  let message: HTMLParagraphElement;
  let run = $state.raw<Progress>({ status: '' });
  let text = $state('');
  let finalizing = $state(false);
  let cancelling = $state(false);

  export function update(next: Progress, status: string, finishing: boolean, cancel: boolean) {
    run = next;
    text = status;
    finalizing = finishing;
    cancelling = cancel || !!next.activity?.startsWith('Cancelling');
  }
  export function focus() { message.focus(); }

  const active = $derived(run.status === 'running');
  const done = $derived(run.status === 'complete');
  const collecting = $derived(run.phase === 'crawling');
  const phases = $derived(run.args?.crawl ? [t('Collect pages'), t('Run checks'), t('Report')] : [t('Run checks'), t('Report')]);
  const stage = $derived(done || finalizing ? phases.length - 1 : collecting ? 0 : phases.length - 2);
  const page = $derived(collecting ? run.crawl?.currentUrl : run.pages?.currentUrl);
  const total = $derived(run.pages?.total ?? 0);
  const completed = $derived(run.pages?.completed ?? 0);
  const measured = $derived(active && !collecting && !cancelling && total > 0 && (completed > 0 || run.lastCheckedCategory));
</script>

<ol class="activity-phases" aria-label={t('Audit stages')}>
  {#each phases as label, i}
    <li aria-current={(active || done) && i === stage ? 'step' : undefined} data-finished={done || (active && i < stage) || undefined}>
      {#if done || (active && i < stage)}
        <span aria-hidden="true" {@attach node => node.replaceChildren(icon('check', 15))}></span>
      {:else}
        <span aria-hidden="true">{i + 1}</span>
      {/if}
      {label}
    </li>
  {/each}
</ol>
<div class="activity-stage">
  <p class="activity-message" bind:this={message} role="status" tabindex="-1">{text}</p>
  {#if measured}<strong>{Math.floor(100 * Math.min(completed, total) / total)}%</strong>{/if}
</div>
{#if active}
  {#if measured}
    <progress class="activity-meter" aria-label={t('Pages checked')} max={total} value={completed}></progress>
  {:else}
    <div class={['activity-scan', {'is-cancelling': cancelling}]} aria-hidden="true"></div>
  {/if}
  {#if collecting && run.crawl}
    <p class="activity-counts">{t('{found} URLs found · {fetched} pages fetched', {found: run.crawl.discovered ?? 0, fetched: run.crawl.crawled ?? 0})}</p>
  {:else if !collecting && total}
    <p class="activity-counts">
      {#if !run.args?.crawl && !completed && run.diagnostics?.httpStatus && !run.lastCheckedCategory}
        {t('Page received (HTTP {status}) · Checks pending', {status: run.diagnostics.httpStatus})}
      {:else}
        {t('{completed} of {total} pages checked', {completed, total})}
        {#if run.lastCheckedCategory} · {t('Last checked: {category}', {category: t(run.lastCheckedCategory)})}{/if}
      {/if}
    </p>
  {/if}
  {#if !finalizing && page && page !== run.url}<p class="run-hint activity-page"><bdi dir="ltr">{page}</bdi></p>{/if}
{/if}
