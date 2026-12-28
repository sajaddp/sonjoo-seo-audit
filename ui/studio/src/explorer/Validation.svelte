<script>
  import { flushSync, tick, untrack } from 'svelte';
  import { language, isolateLtr, t } from '../../../workbench/locale.js';
  import { reportHref, urlDetailHref } from '../../../workbench/core.js';
  import { planScope } from './ValidationAction.svelte';
  import DataTable from '../start/DataTable.svelte';

  let { context } = $props();
  const outcomes = [
    ['resolved', 'resolved', 'Resolved', 'ok'],
    ['persistent', 'persistent', 'Persistent', 'warning'],
    ['improved', 'improved', 'Improved', 'ok'],
    ['regressed', 'regressed', 'Regressed', 'danger'],
    ['newly-detected', 'newlyDetected', 'Newly detected', 'danger'],
    ['inconclusive', 'inconclusive', 'Inconclusive', 'warning'],
  ];
  const states = { pass: 'Passed', warn: 'Warning', fail: 'Failed', 'not-measured': 'Not measured' };
  const pageSize = 25;
  const number = new Intl.NumberFormat(language);
  const { baselineAuditId, plan, outcome } = untrack(() => context.result.extras.fixValidation);
  const { counts = {}, items = [], status, coverage } = outcome;
  const baseline = reportHref(baselineAuditId);
  const saved = history.state?.validation;
  let selected = $state(items.some(item => item.status === saved?.selected) ? saved.selected : '');
  let visible = $derived(selected ? items.filter(item => item.status === selected) : items);
  let offset = $state(untrack(() => Number.isSafeInteger(saved?.offset) && saved.offset >= 0 && saved.offset < visible.length ? saved.offset : 0));
  let shown = $derived(visible.slice(offset, offset + pageSize));
  let grid = $state(), title = $state();

  function href(item, original, result) {
    const inventory = original ? plan.baselineHasInventory : context.result.extras.crawlIndex?.available;
    const hash = inventory && item.url && ['fail', 'warn'].includes(result.status)
      ? urlDetailHref(item.url, 'validation-' + context.id, item.ruleId) : '#finding-' + encodeURIComponent(item.ruleId);
    return (original ? baseline : '') + hash;
  }

  function remember(anchor) {
    const link = anchor ? [...grid.querySelectorAll('a')].indexOf(anchor) : undefined;
    history.replaceState({ validation: { selected, offset, link } }, '');
  }

  function filter(id) {
    selected = selected === id ? '' : id;
    offset = 0;
    remember();
  }

  async function change(button, direction) {
    offset += direction * pageSize;
    remember();
    await tick();
    if (button.disabled) title.focus();
  }

  export function openHash() {
    if (history.state?.validation?.link == null) return false;
    flushSync();
    const anchor = grid?.querySelectorAll('a')[history.state?.validation?.link];
    if (!anchor) return false;
    anchor.focus({ preventScroll: true });
    anchor.scrollIntoView({ block: 'center' });
    return true;
  }
</script>

{#snippet pill(value)}
  {const result = $derived(outcomes.find(([id]) => id === value) ?? outcomes.at(-1))}
  <span class="pill {result[3]}">{t(result[2])}</span>
{/snippet}

{#snippet filters()}
  <div class="validation-counts" role="group" aria-label={t('Filter validation evidence')}>
    {#each outcomes as [id, key, label, tone]}
      {const size = $derived(Number.isFinite(counts[key]) ? number.format(counts[key]) : '—')}
      {#if items.some(item => item.status === id)}
        <button type="button" class="button" data-outcome={id} aria-pressed={selected === id} onclick={() => filter(id)}>
          <span>{t(label)}</span><strong class={tone}>{size}</strong>
        </button>
      {:else}
        <div><span>{t(label)}</span><strong>{size}</strong></div>
      {/if}
    {/each}
  </div>
{/snippet}

<header class="row validation-links">
  <h2 tabindex="-1">{t('Fix validation')}</h2>
  {@render pill(status)}
  <span class="muted">{planScope(plan)} · {t('Selected checks only')}</span>
  <a href={baseline}>{t('Open original audit')}</a>
</header>
{#if coverage?.reason}<p class="validation-coverage">{coverage.reason}</p>{/if}
{#if !items.length}
  {@render filters()}
  <p class="muted">{t('No comparable issue evidence is available.')}</p>
{:else}
  <section class="validation-evidence" aria-labelledby="validation-evidence-title">
    <h3 id="validation-evidence-title" tabindex="-1" bind:this={title}>{t('Validation evidence')}</h3>
    {@render filters()}
    {#if outcome.truncated}
      <p class="muted">{t('Showing evidence for {count} of {total} recorded outcomes.', { count: number.format(items.length), total: number.format(outcome.total) })}</p>
    {/if}
    <div class="validation-table" bind:this={grid}>
      <DataTable label={t('Before and after evidence')} headers={['Check and URL', 'Result', 'Original audit', 'Validation audit']}>
        {#each shown as item}
          <tr>
            <td><div class="validation-observation">
              <strong>{item.ruleName || item.ruleId}</strong>
              {#if item.url}<p class="investigation-address">{item.url}</p>{/if}
            </div></td>
            <td><div class="validation-observation">
              {@render pill(item.status)}
              {#if item.reason && item.reason !== coverage?.reason}<p>{item.reason}</p>{/if}
            </div></td>
            {#each [true, false] as original}
              {const result = $derived(original ? item.before : item.after)}
              <td><div class="validation-observation">
                <strong class="validation-mobile-label">{t(original ? 'Original audit' : 'Validation audit')}</strong>
                {#if result}
                  <div class="validation-observation">
                    <strong data-status={result.status}>{t(states[result.status] ?? 'Evidence unavailable')}</strong>
                    {#if result.message}<p dir="auto">{result.message}</p>{/if}
                  </div>
                  <a href={href(item, original, result)} onclick={event => remember(event.currentTarget)}
                    aria-label={t(original ? 'Open original evidence for {rule} on {url}' : 'Open validation evidence for {rule} on {url}',
                      { rule: item.ruleName || item.ruleId, url: isolateLtr(item.url) })}>
                    {t(original ? 'Open original evidence' : 'Open validation evidence')}
                  </a>
                {:else}
                  <span class="muted">{t('Evidence unavailable')}</span>
                {/if}
              </div></td>
            {/each}
          </tr>
        {/each}
      </DataTable>
    </div>
    <nav class="row validation-pagination" aria-label={t('Validation evidence pages')}>
      <button type="button" class="button" hidden={visible.length <= pageSize} disabled={!offset} onclick={event => change(event.currentTarget, -1)}>{t('Previous')}</button>
      <p class="validation-feedback" role="status">{visible.length === 1 ? t('1 result') : t('Showing {range} of {count}', {
        range: isolateLtr(number.format(offset + 1) + '–' + number.format(offset + shown.length)), count: number.format(visible.length),
      })}</p>
      <button type="button" class="button" hidden={visible.length <= pageSize} disabled={offset + pageSize >= visible.length}
        onclick={event => change(event.currentTarget, 1)}>{t('Next')}</button>
    </nav>
  </section>
{/if}
