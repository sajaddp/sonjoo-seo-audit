<script>
  import { tick, untrack } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import ExtractionRule from './ExtractionRule.svelte';

  let { site, initial = [], network } = $props();
  const maxRules = 100;
  let rows = $state(untrack(() => initial.map(rule => ({ rule }))));
  let add;

  async function append() {
    if (rows.length >= maxRules) return;
    rows.push({ rule: {} });
    await tick();
    rows.at(-1)?.editor?.focus();
  }

  async function remove(index) {
    rows.splice(index, 1);
    await tick();
    if (rows.length) (rows[index] ?? rows.at(-1)).editor.focusSummary();
    else add.focus();
  }

  export function rules() { return rows.map(row => row.editor.value()); }
</script>

<details class="run-disclosure">
  <summary><span>{t('Custom extraction')}{rows.length ? ' (' + rows.length + ')' : ''}</span></summary>
  <div class="run-disclosure-body profile-section">
    {#if !rows.length}<p class="muted">{t('Add a rule to collect a value from every checked page.')}</p>{/if}
    <div class="profile-extraction-rules">
      {#each rows as row, index (row)}
        <ExtractionRule {site} {network} rule={row.rule} bind:this={row.editor} remove={() => remove(index)} />
      {/each}
    </div>
    <div class="row"><button type="button" class="button" bind:this={add} onclick={append} disabled={rows.length >= maxRules}>{t('Add extraction rule')}</button></div>
    {#if rows.length >= maxRules}<p class="muted">{t('This profile has reached the {limit}-rule limit.', { limit: maxRules })}</p>{/if}
  </div>
</details>
