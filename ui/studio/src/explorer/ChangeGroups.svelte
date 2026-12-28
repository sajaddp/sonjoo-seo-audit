<script>
  import { t } from '../../../workbench/locale.js';
  import { reportHref } from '../../../workbench/core.js';
  import { ruleOutcomes, items } from './comparison.js';
  import EvidenceDisclosure from './EvidenceDisclosure.svelte';
  import PagedTable from './PagedTable.svelte';

  let { rows, groups, previous, current } = $props();
  const firstPopulated = $derived(groups.find(([key]) => items(rows?.[key]).length)?.[0]);
</script>

{#snippet evidence(row)}
  <div class="investigation-evidence-links">
    {#each [[row.from, previous, 'Previous'], [row.to, current, 'Current']] as [status, audit, phase]}
      {#if status}
        <a href={reportHref(audit.auditId) + '#finding-' + encodeURIComponent(row.ruleId)}
          aria-label={t('{phase} evidence for {name}', { phase: t(phase), name: row.ruleName ?? row.ruleId })}>{t(phase)}</a>
      {/if}
    {/each}
  </div>
{/snippet}

<div class="investigation-findings investigation-rule-differences">
  {#each groups as [key, label]}
    {const changes = $derived(items(rows?.[key]))}
    <EvidenceDisclosure label={t(label)} detail={false} size={changes.length} expanded={key === firstPopulated}>
      <PagedTable label={t(label)} headers={['Rule', 'Previous', 'Current', 'Evidence']} rows={changes}>
        {#snippet children(row)}
          <td>
            <div class="investigation-rule">
              <strong>{row.ruleName ?? row.ruleId}</strong>
              <code>{row.ruleId}</code>
              {#if row.message}<span>{row.message}</span>{/if}
              <div class="investigation-rule-compact">{@render evidence(row)}</div>
            </div>
          </td>
          {#each [row.from, row.to] as status}
            {const outcome = $derived(ruleOutcomes[status] ?? [status ?? t('Not measured'), ''])}
            <td><span class={['pill', outcome[1]]}>{outcome[0]}</span></td>
          {/each}
          <td>{@render evidence(row)}</td>
        {/snippet}
      </PagedTable>
    </EvidenceDisclosure>
  {/each}
</div>
