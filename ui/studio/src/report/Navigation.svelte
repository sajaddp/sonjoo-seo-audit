<script>
  import { t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';
  let { tabs, sidebar = false, priority } = $props();
  let selected = $state('');
  let parent = $state('');
  let fix = $state('#fix-queue');
  const symbols = { report:'summary', 'fix-validation':'check', 'fix-queue':'issues', 'search-console':'search',
    'crawl-explorer':'book', 'site-architecture':'scope-crawl', 'audit-comparison':'compare' };
  const visible = $derived(tabs.filter(([key,,,hidden]) => !hidden && key in symbols));
  const priorityCount = $derived(tabs.find(([key]) => key === 'fix-queue')?.[2]);
  const current = $derived(parent === 'report-findings' ? 'fix-queue' : parent === 'crawl-comparison' ? 'audit-comparison' : parent);
  export function activate(key, source) { selected = key; parent = source; }
  export function linkFix(href) { fix = href; }
</script>

{#if sidebar}
  <nav class="context-nav report-nav" aria-label={t('Report sections')} data-heading={t('Audit report')}>
    {#each visible as [key,title]}
      <a href={'#'+key} {title} aria-current={current === key ? 'location' : undefined}>
        <Icon name={symbols[key]} size={17}/>{title}
      </a>
    {/each}
  </nav>
{:else}
  <select class="report-jump" aria-label={t('Report section')} value={current} onchange={event => location.hash = event.currentTarget.value}>
    {#each visible as [key,title]}<option value={key}>{title}</option>{/each}
  </select>
  <nav class="issue-views" aria-label={t('Issue views')} hidden={!['fix-queue','report-findings'].includes(selected)}>
    <a href={fix} aria-current={selected === 'fix-queue'?'location':undefined}>
      {priority} {#if priorityCount > 0}<span aria-hidden="true">({priorityCount})</span>{/if}
    </a>
    <a href="#report-findings" aria-current={selected === 'report-findings'?'location':undefined}>{t('All checks')}</a>
  </nav>
  {#if tabs.some(([key,,,hidden]) => key === 'crawl-comparison' && !hidden)}
    <nav class="issue-views" aria-label={t('Comparison type')} hidden={!['audit-comparison','crawl-comparison'].includes(selected)}>
      <a href="#audit-comparison" aria-current={selected === 'audit-comparison'?'location':undefined}>{t('Audits')}</a>
      <a href="#crawl-comparison" aria-current={selected === 'crawl-comparison'?'location':undefined}>{t('Crawl URLs')}</a>
    </nav>
  {/if}
{/if}
