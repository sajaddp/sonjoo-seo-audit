<script>
  import { tick } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { reportHref } from '../../../workbench/core.js';
  import { download } from '../../../workbench/tools.js';
  import DataTable from '../start/DataTable.svelte';
  import Icon from '../Icon.svelte';
  import { focusItem } from './comparison.js';

  let { data, label } = $props();
  const columns = { ruleName:'Rule name', previous:'Previous', current:'Current', delta:'Difference', percent:'Relative change' };
  const labels = { new:'New', increased:'Increased', decreased:'Decreased', unchanged:'Unchanged', incomplete:'Incomplete', unmeasured:'Not measured', incompatible:'Not comparable' };
  const limit = 15;
  let search = $state(''), change = $state(''), sort = $state(''), descending = $state(true);
  let offset = $state(0), table = $state();
  const rows = $derived(data.ruleChanges.filter(row => (!change || change === row.change)
    && (t(row.ruleName)+' '+row.ruleName+' '+row.ruleId).toLowerCase().includes(search.trim().toLowerCase())).sort((a,b) => {
    if (!sort) return Math.abs(b.delta ?? 0) - Math.abs(a.delta ?? 0);
    const x = a[sort], y = b[sort];
    if (x == null || y == null) return Number(x == null) - Number(y == null);
    return (descending ? -1 : 1) * (sort === 'ruleName' ? t(x).localeCompare(t(y)) : x - y);
  }));
  function order(key) {
    descending = key === sort ? !descending : key !== 'ruleName';
    sort = key;
    offset = 0;
  }
  async function move(start) {
    offset = start;
    await tick();
    focusItem(table, 'start');
  }
  const signed = n => (n > 0 ? '+' : '') + n;
  function relative(n) {
    if (n == null) return '—';
    if (n && Math.abs(n) < 0.01) return n > 0 ? '<0.01%' : '>−0.01%';
    if (n > -100 && n <= -99.995) return '>−100%';
    return signed(Number(n.toFixed(2)))+'%';
  }
  function save() {
    download('rule-changes.json', JSON.stringify({
      previous: data.previous.auditId, current: data.current.auditId,
      previousPages: data.previous.pagesAudited, currentPages: data.current.pagesAudited,
      coverage: data.comparisonCoverage, engineChanged: data.engineChanged, scoringModelChanged: data.scoringModelChanged,
      settingsChanged: data.measurementDifferences?.filter(d => d.material).map(d => d.option), ruleChanges: rows
    }, null, 2), 'application/json');
  }
</script>

<p class="muted">{t('Affected / measured URLs per rule. A lower count alone does not confirm a fix.')}</p>
<div class="investigation-picker">
  <div class="field investigation-field"><label for="rule-search">{t('Search rules')}</label><input id="rule-search" type="search" bind:value={search} oninput={() => offset=0}/></div>
  <div class="field investigation-field"><label for="rule-change">{t('Change')}</label>
    <select id="rule-change" bind:value={change} onchange={() => offset=0}>
      <option value="">{t('All changes')}</option>
      {#each Object.entries(labels) as [key,title]}<option value={key}>{t(title)}</option>{/each}
    </select>
  </div>
  <button type="button" disabled={!rows.length} onclick={save}>{t('Export comparison')} · JSON</button>
</div>
<p role="status" class="investigation-result-status">{#if rows.length}<bdi dir="ltr">{offset+1}–{Math.min(offset+limit,rows.length)} / {rows.length}</bdi>{:else}{t('No matching results.')}{/if}</p>
{#if rows.length}
  <p class="muted hint">{t('Scroll for more columns →')}</p>
  <DataTable {label} bind:viewport={table}>
    {#snippet head()}
      {#each Object.entries(columns) as [key,title]}
        <th scope="col" aria-sort={sort === key ? descending ? 'descending' : 'ascending' : undefined}>
          <button type="button" class="inline-action" aria-label={t('Sort by {column}',{column:t(title)})} onclick={() => order(key)}>
            {t(title)}{#if sort === key}<Icon name="chevronDown" class={descending?'':'ascending'} size={14}/>{/if}
          </button>
        </th>
      {/each}
    {/snippet}
      {#each rows.slice(offset,offset+limit) as row}
        <tr>
          <th scope="row"><div class="investigation-rule"><bdi>{t(row.ruleName)}</bdi><code dir="ltr">{row.ruleId}</code></div></th>
          {#each ['previous','current'] as side}
            <td>
              {#if row[side+'Recorded']}
                <a href={reportHref(data[side].auditId)+'#finding-'+encodeURIComponent(row.ruleId)}>
                  <span class="sr-only">{t(columns[side])} · {t(row.ruleName)} · </span>
                  {#if row[side] == null}{t('Not measured')}{:else}<bdi dir="ltr">{row[side]} / {row[side+'Measured']}</bdi>{/if}
                </a>
              {:else}{t('Unavailable')}{/if}
            </td>
          {/each}
          <td>{#if row.delta != null}<strong dir="ltr">{signed(row.delta)}</strong> · {/if}{t(labels[row.change])}</td>
          <td><bdi dir="ltr">{relative(row.percent)}</bdi></td>
        </tr>
      {/each}
  </DataTable>
{/if}
{#if rows.length > limit}
  <div class="investigation-picker">
    <button type="button" disabled={!offset} onclick={() => move(offset-limit)}>{t('Previous rules')}</button>
    <button type="button" disabled={offset+limit>=rows.length} onclick={() => move(offset+limit)}>{t('Next rules')}</button>
  </div>
{/if}

<style>
  .hint { display:none; }
  @media (max-width:760px) { .hint { display:block; } }
  .inline-action { display:inline-flex; align-items:center; gap:4px; white-space:nowrap; }
  .inline-action :global(.ascending) { transform:rotate(180deg); }
  th[scope=row] { background:transparent; color:inherit; border-top:1px solid var(--line); text-align:start; min-width:12rem; overflow-wrap:anywhere; }
  td { white-space:nowrap; }
</style>
