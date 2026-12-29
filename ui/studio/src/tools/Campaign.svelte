<script>
  import { t } from '../../../workbench/locale.js';
  import { campaign } from '../../../workbench/tools.js';
  const fields = [
    ['source','Source','newsletter'], ['medium','Medium','email'], ['campaign','Campaign name','spring_sale'],
    ['term','Term (optional)','shoes'], ['content','Content (optional)','header_link']
  ];
  let destination = $state('');
  let values = $state({});
  let replace = $state(false);
  let message = $state('');
  const result = $derived(campaign(destination.trim(), values, replace));
  async function copy() {
    const url = result.url;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      if (result.url === url) message = t('Copied');
    } catch {
      if (result.url === url) message = t('Clipboard unavailable. Select the text and copy manually.');
    }
  }
</script>

<label class="field">{t('Destination')}<input type="url" dir="ltr" placeholder="https://example.com/" bind:value={destination}
  oninput={() => { replace = false; message = ''; }}/></label>
{#if result.existing?.length}
  <div class="stack">
    <p dir="ltr">{result.existing.join(' · ')}</p>
    <label><input type="checkbox" bind:checked={replace} onchange={() => message = ''}/> {t('Replace existing campaign fields, including empty optional fields')}</label>
  </div>
{/if}
<div class="campaign-fields">
  {#each fields as [key,label,placeholder]}
    <label class="field">{t(label)}<input dir="auto" {placeholder} bind:value={values[key]} oninput={() => message = ''}/></label>
  {/each}
</div>
<p role="status">{destination ? t(result.error) || '' : t('Enter a destination, source, medium and campaign name.')}</p>
<label class="field">{t('Campaign URL')}<textarea readonly dir="ltr" rows="3" value={result.url || ''}></textarea></label>
{#if result.url}
  <div class="row"><button type="button" onclick={copy}>{t('Copy')}</button><span role="status">{message}</span></div>
{/if}
