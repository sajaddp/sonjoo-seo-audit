<script>
  import { tick } from 'svelte';
  import { affectedReach, repairName } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  import { effort, efforts, impact } from '../../../workbench/planning.js';
  import { fixHash, findingHash } from './rules.js';

  let { fixes, rows, estimates } = $props();
  const impacts = ['Critical', 'High', 'Moderate', 'Limited', 'Verify first'];
  const band = key => t(key === 'Medium' ? 'Medium effort' : key);
  const blockers = $derived(fixes.filter(f => impact(f) === 'Critical'));
  let open = $state(false);
  let filter = $state('');
  let offset = $state(0);
  let summary = $state();
  const size = 10;
  const cell = fix => impact(fix) + ' · ' + effort(fix,estimates);
  const counts = $derived.by(() => {
    const totals = new Map();
    for (const fix of rows) {
      const key = cell(fix);
      totals.set(key,(totals.get(key) ?? 0)+1);
    }
    return totals;
  });
  const matches = $derived(filter ? rows.filter(f => cell(f) === filter) : rows);
  const start = $derived(offset >= matches.length ? 0 : offset);
  export function reset() { filter = ''; offset = 0; }
  async function select(key, page = 0) {
    filter = key;
    offset = page;
    await tick();
    summary.focus();
  }
  async function change(control,id) {
    if (control.value) estimates.set(id,control.value);
    else estimates.delete(id);
    await tick();
    if (!control.isConnected) summary.focus();
  }
</script>

<details class="repair-matrix" bind:open>
  <summary>{t('Impact and effort')}</summary>
  {#if open}
    {#if blockers.length}
      <div class="report-snapshot-note">{t('Critical')} ·
        {#each blockers as fix}<p><a href={fixHash(fix.ruleId)}>{t(repairName(fix))}</a> · {t(fix.priorityReason)}</p>{/each}
      </div>
    {/if}
    <p class="muted">{t('Select a count to see repairs. Estimates apply only to this open report.')}</p>
    <div class="stack">
      <div class="matrix-scroll">
        <table>
          <thead><tr><th scope="col">{t('Impact / Effort')}</th>{#each efforts as level}<th scope="col">{band(level)}</th>{/each}</tr></thead>
          <tbody>
            {#each impacts as group}
              <tr><th scope="row">{t(group)}</th>
                {#each efforts as level}
                  {const key = $derived(group + ' · ' + level)}
                  {const count = $derived(counts.get(key))}
                  <td>{#if count}<button type="button" aria-pressed={filter === key} aria-label={t(group)+' · '+band(level)+' · '+count}
                    onclick={()=>select(filter === key ? '' : key)}>{count}</button>{:else}—{/if}</td>
                {/each}
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div class="row"><strong tabindex="-1" role="status" bind:this={summary}>{filter ? filter.split(' · ').map(band).join(' · ')+' · ' : ''}{matches.length} / {rows.length}</strong>
        {#if filter}<button type="button" onclick={()=>select('')}>{t('Show all')}</button>{/if}
      </div>
      {#each matches.slice(start,start+size) as fix (fix.ruleId)}
        <div class="repair-plan-row">
          <div>
            <a href={fixHash(fix.ruleId)}>{t(repairName(fix))}</a> · {t(impact(fix))} · {band(effort(fix,estimates))}
            <p>{t(fix.status === 'fail' ? 'Failed' : fix.status === 'warn' ? 'Warning' : 'Needs verification')} · {affectedReach(fix)}{fix.sharedCause?' · '+fix.sharedCause.kind:''}</p>
            {#if fix.targetScope !== 'inventory'}
              {#each fix.affectedRuleIds ?? [fix.ruleId] as id}<a href={findingHash(id)}>{id} </a>{/each}
            {/if}
          </div>
          <label>{t('Estimated effort')}
            <select data-estimate={fix.ruleId} aria-label={t('Estimated effort')+' · '+t(repairName(fix))}
              value={estimates.get(fix.ruleId) ?? ''} onchange={event=>change(event.currentTarget,fix.ruleId)}>
              <option value="">{t('Automatic')}</option>{#each efforts as value}<option {value}>{band(value)}</option>{/each}
            </select>
          </label>
        </div>
      {/each}
      {#if matches.length > size}
        <div class="row">
          <button type="button" disabled={!start} onclick={()=>select(filter,start-size)}>{t('Previous')}</button>
          <button type="button" disabled={start+size>=matches.length} onclick={()=>select(filter,start+size)}>{t('Next')}</button>
          {start+1}–{Math.min(matches.length,start+size)}
        </div>
      {/if}
    </div>
    <details><summary>{t('How estimates work')}</summary>
      <p>{t('Access and safety blockers are critical. Wider reach raises impact. Verify uncertain findings first.')}</p>
      <p>{t('Small for a single metadata edit, medium for a shared fix, large for a migration. These estimates do not predict traffic or delivery time.')}</p>
    </details>
  {/if}
</details>
