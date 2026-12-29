<script>
  import { t } from '../../../workbench/locale.js';
  import { quantity } from './coverage.js';
  import { focusItem } from './comparison.js';
  import DataTable from '../start/DataTable.svelte';

  let { row, returnTo } = $props();
  const previous = $derived(row.before?.entities);
  const current = $derived(row.after?.entities);
  const keys = (a, b) => [...new Set([...Object.keys(a), ...Object.keys(b)])];
  const entities = $derived(row.schemaState === 'unverified' ? [] : keys(previous, current)
    .map(key => [key, difference(previous, current, key)])
    .sort(([, a], [, b]) => Number(a === 'Unchanged') - Number(b === 'Unchanged')));
  let selected = $state();
  const key = $derived(selected ?? entities[0]?.[0]);
  const before = $derived(key != null && Object.hasOwn(previous, key) ? previous[key] : {});
  const after = $derived(key != null && Object.hasOwn(current, key) ? current[key] : {});

  function reason(value) {
    if (value && typeof value === 'object') return t('{count} recorded', { count: quantity(Object.keys(value).length) });
    return t({ invalid: 'Invalid JSON-LD', limited: 'Capture limit reached', ambiguous: 'Ambiguous identity' }[value] ?? 'Missing capture');
  }

  function difference(a, b, field) {
    if (!Object.hasOwn(a, field)) return 'Added';
    if (!Object.hasOwn(b, field)) return 'Removed';
    return JSON.stringify(a[field]) === JSON.stringify(b[field]) ? 'Unchanged' : 'Modified';
  }
</script>

<section class="investigation-stack comparison-review">
  <h3 tabindex="-1">{t('Content evidence')}</h3>
  <div class="investigation-picker">
    <bdi>{row.url}</bdi>
    <button type="button" onclick={() => focusItem(returnTo)}>{t('Back to results')}</button>
  </div>
  <div class="comparison-samples">
    {#each [['Previous body', row.before], ['Current body', row.after]] as [label, observation]}
      <div>
        <h4>{t(label)}{observation?.limited ? ' · ' + t('Partial') : ''}</h4>
        <p dir="auto">{observation?.text == null ? t('Missing capture') : observation.text || t('Empty body')}</p>
      </div>
    {/each}
  </div>
  <h4>{t('Structured data')}</h4>
  {#if row.schemaState === 'unverified'}
    <p>{t('Previous · {before}. Current · {after}. Changes cannot be confirmed.', { before: reason(previous), after: reason(current) })}</p>
  {:else if !entities.length}
    <p>{t('Neither page contained JSON-LD.')}</p>
  {:else}
    <div class="investigation-stack">
      <div class="field investigation-field">
        <label for="comparison-entity">{t('JSON-LD entity')}</label>
        <select id="comparison-entity" bind:value={selected}>
          {#each entities as [id, change]}<option value={id}>{t(change)} · {id}</option>{/each}
        </select>
      </div>
      <div class="comparison-rows">
        <DataTable label={t('JSON-LD properties')} headers={['Property', 'Change', 'Previous', 'Current']}>
          {#each keys(before, after) as field}
            <tr>
              <td><bdi>{field}</bdi></td>
              <td>{t(difference(before, after, field))}</td>
              {#each [before, after] as side}
                <td>
                  {#if Object.hasOwn(side, field)}<bdi>{JSON.stringify(side[field])}</bdi>
                  {:else}<span class="muted">{t('Absent')}</span>{/if}
                </td>
              {/each}
            </tr>
          {/each}
        </DataTable>
      </div>
    </div>
  {/if}
</section>
