<script lang="ts">
  import { icon } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';
  const symbol = (name: string) => (node: Element) => { node.replaceChildren(icon(name, 18)); };
  type Repair = {
    symbol: string;
    href: string; name: string; status: string; label: string;
    reason: string; reach: string; distribution?: string;
  };
  let { rows, heading }: { rows: Repair[]; heading: string } = $props();
</script>

<div class="report-priority-head flex items-center justify-between gap-3">
  <h3 tabindex="-1">{heading}</h3>
  {#if rows.length}
    <a href="#fix-queue?all">{t('All issues')}</a>
  {/if}
</div>
{#if rows.length}
  <ol class="report-priority-list">
    {#each rows as row}
      <li>
        <a href={row.href}>
          <span class="priority-symbol" data-status={row.status}>
            <span {@attach symbol(row.symbol)}></span>
          </span>
          <span><strong dir="auto">{row.name}</strong>{#if row.reason}<small dir="auto">{row.reason}</small>{/if}</span>
          <span>{#if row.status !== 'verify'}<small>{row.distribution || row.label}</small>{/if}<small>{row.reach}</small></span>
          <span class="priority-arrow" {@attach symbol('chevron')}></span>
        </a>
      </li>
    {/each}
  </ol>
{:else}
  <p class="muted">{t('No prioritized fixes')} · <a href="#report-findings">{t('Review all checks')}</a></p>
{/if}
