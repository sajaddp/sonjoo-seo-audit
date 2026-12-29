<script>
  import { t } from '../../../workbench/locale.js';
  import { safeAddress } from '../../../workbench/core.js';
  let { data } = $props();
</script>

{#snippet address(value)}
  {#if safeAddress(value)}<a href={safeAddress(value)} dir="ltr" rel="noopener noreferrer" target="_blank">{value}</a>
  {:else}<span>{value || '—'}</span>{/if}
{/snippet}

{#snippet facts(rows)}
  <dl class="report-small-facts">
    {#each rows as [label,value,kind]}
      <div>
        {#if kind==='advisory'}
          <dt><span><code dir="ltr">{label}</code><small class="muted"> {t('· Schema.org guidance')}</small></span></dt>
          <dd><div>{value[0]}<p>{value[1]}</p><p>{value[2]}</p>{@render address(value[3])}</div></dd>
        {:else}
          <dt>{label}</dt>
          <dd>{#if kind==='url'}{@render address(value)}{:else if kind==='id'}<bdi>{value}</bdi>{:else}{value}{/if}</dd>
        {/if}
      </div>
    {/each}
  </dl>
{/snippet}

{#if data}
  <div class="report-evidence-facts">
    {#if data.facts.length}{@render facts(data.facts)}{/if}
    {#if data.targets.length}
      <h4>{t('Elements to review')}</h4>
      <ul>{#each data.targets as target}<li><code dir="ltr">{target}</code></li>{/each}</ul>
    {/if}
    {#if data.structured}
      {const schema = $derived(data.structured)}
      <section>
        <h4>{t('Structured data')}</h4>
        <p>Schema.org {schema.schemaOrg} · Google Search Central {schema.googleSearchCentral}</p>
        <p>{t('JSON-LD scripts parsed {parsed}, errors {errors}. HTML syntax unchecked. Actual search appearance is unknown.', { parsed: schema.syntax.jsonParsed, errors: schema.syntax.jsonErrors })}</p>
        {#each data.entities as entity}
          <details class="report-disclosure"><summary>{entity.title}</summary>{@render facts(entity.rows)}</details>
        {/each}
        {#if schema.unsupported.length}<p>{schema.unsupported.join(', ')}</p>{/if}
        {#if schema.truncated}<p>{t('Evidence limit reached. Some items were omitted.')}</p>{/if}
      </section>
    {/if}
    {#if data.broken.length}
      <section class="report-broken-targets"><h4>{t('Broken link targets')}</h4>
        <ul>{#each data.broken as target}<li>{@render address(target.href)}<span class="muted">HTTP {target.statusCode}</span></li>{/each}</ul>
      </section>
    {/if}
    {#if data.signals.length}<ul>{#each data.signals as signal}<li>{signal}</li>{/each}</ul>{/if}
    {#if data.sources.length}
      <ul>{#each data.sources as source}<li>{source.label?source.label+' · ':''}{@render address(source.url)}</li>{/each}</ul>
    {/if}
    {#if data.access.length}
      <details class="report-disclosure"><summary>{t('Crawler access by provider')}</summary>
        <ul class="report-crawler-access">{#each data.access as [name,value]}<li><strong>{name}</strong><span>{value}</span></li>{/each}</ul>
      </details>
    {/if}
    {#if data.references.length}
      <details class="report-disclosure"><summary>{t('/llms.txt references')}</summary>
        <ul>{#each data.references as ref}<li>{ref}</li>{/each}</ul>
      </details>
    {/if}
  </div>
{/if}
