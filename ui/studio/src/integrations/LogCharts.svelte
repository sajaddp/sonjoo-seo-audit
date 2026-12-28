<script>
  import { t } from '../../../workbench/locale.js';
  import { tick } from 'svelte';
  import { chartNames } from '../../../workbench/logs.js';

  let { series, charts = null, save, explore, interval, changeInterval, customize } = $props();
  let order = $derived([...(charts ?? ['requests'])]);
  let controls = $state();

  async function move(key, index, enabled) {
    if (index >= 0) order.splice(index, 1);
    if (enabled) order.splice(index < 0 ? order.length : index - 1, 0, key);
    order = [...order];
    await tick();
    controls.querySelector('[data-chart="' + key + '"]').focus();
  }

  function value(key, b) {
    return { requests: b.events, urls: b.distinctUrls, classes: b.events, bytes: b.totalBytes, duration: b.durationUs.average }[key];
  }
</script>

{#if customize}
  <div class="row log-trends">
    <label class="field"><span class="label">{t('Time buckets')}</span>
      <select value={interval} onchange={event => changeInterval(event.currentTarget.value)}>
        <option value="day">{t('Daily')}</option><option value="hour">{t('Hourly')}</option>
      </select>
    </label>
    <details bind:this={controls}>
      <summary>{t('Customize charts')}</summary>
      <div class="stack">
        {#each new Set([...order, ...Object.keys(chartNames)]) as key (key)}
          {const index = $derived(order.indexOf(key))}
          <div class="row">
            <label><input type="checkbox" checked={index >= 0} data-chart={key}
              onchange={event => move(key, index, event.currentTarget.checked)}/> {chartNames[key]}</label>
            {#if index > 0}
              <button type="button" aria-label={'Move ' + chartNames[key] + ' up'} onclick={() => move(key, index, true)}>{t('Move up')}</button>
            {/if}
          </div>
        {/each}
      </div>
      <div class="row">
        <button type="button" onclick={() => save(order)}>{t('Save charts')}</button>
        <button type="button" onclick={() => save(null)}>{t('Reset charts')}</button>
      </div>
    </details>
  </div>
{/if}
{#if series?.notice}
  <p role="status">{series.notice}</p>
{:else if series && !series.buckets.length}
  <p>{t('No matching requests for these filters.')}</p>
{:else if series}
  <div class="stack">
    <small>{t('All filtered requests by')} {series.interval}{t('. Gaps mean no matching records. Select a time to inspect requests.')}</small>
    {#each charts ?? ['requests'] as key}
      {const max = $derived(Math.max(1, ...series.buckets.map(b => value(key, b))))}
      <figure class="log-chart">
        <figcaption class="label">{chartNames[key]}</figcaption>
        {#each series.buckets as b}
          {const n = $derived(value(key, b))}
          {const samples = $derived(key === 'bytes' ? b.byteSamples : key === 'duration' ? b.durationUs.samples : null)}
          <button type="button" disabled={!b.events} onclick={event => explore(event.currentTarget, undefined, b)}>
            <span>{[b.time, b.url].filter(Boolean).join(' · ')}</span>
            {#if key === 'classes' && b.events}
              <span class="log-classes">
                {#each Object.entries(b.classes) as [code, count]}
                  <span>{code} · {count}<meter min="0" {max} value={count} aria-hidden="true"></meter></span>
                {/each}
              </span>
            {:else}
              <meter min="0" {max} value={n ?? 0} aria-hidden="true"></meter>
            {/if}
            <strong>{b.events ? (n?.toLocaleString() ?? 'Unknown') + (samples == null ? '' : ' · ' + samples + ' samples') : 'Gap'}</strong>
          </button>
        {/each}
      </figure>
    {/each}
  </div>
{/if}
