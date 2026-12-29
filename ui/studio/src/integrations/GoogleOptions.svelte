<script>
  import GoogleAccount from './GoogleAccount.svelte';
  import { t } from '../../../workbench/locale.js';

  let { describe } = $props();
  let method = $state('none');
  let initialized = $state(false);
  let pages = $state(), choices = $state(), account = $state();

  function select(event) {
    method = event.target.value;
    describe({ none: t('Off'), csv: t('CSV file'), google: t('Google account') }[method]);
    if (method === 'google') {
      if (initialized) refresh();
      initialized = true;
    }
  }

  export function field() {
    return method === 'csv' ? pages : choices.querySelector(':checked');
  }

  export function refresh() { return account?.refresh(); }

  export async function input() {
    if (method === 'none') return undefined;
    if (method === 'google') return account.input();
    const file = pages.files[0];
    if (!file) throw new Error(t('Choose Pages.csv from your Search Console export.'));
    if (file.size > 1536 * 1024) throw new Error(t('Choose a file up to 1.5 MiB.'));
    try {
      return { method: 'csv', input: new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer()) };
    } catch { throw new Error(t('Choose a readable UTF-8 Pages.csv file.')); }
  }
</script>

<legend>Google Search Console</legend>
<small class="muted">{t('Optional. Add clicks and impressions from a Pages.csv file or your Google account.')}</small>
<div class="google-methods" bind:this={choices}>
  {#each [['none', 'Without Search Console'], ['csv', 'Import CSV'], ['google', 'Connect Google Search Console']] as [value, label]}
    <label><input type="radio" name="google-method" {value} checked={method === value} onchange={select}/>{t(label)}</label>
  {/each}
</div>
<div class="stack" hidden={method !== 'csv'}>
  <p>{t('In Search Console, open Performance → Search results. Choose your dates, then Export → Download CSV. Unzip the download and choose Pages.csv.')}</p>
  <div class="field"><label class="label" for="google-pages">Pages.csv</label>
    <input bind:this={pages} id="google-pages" type="file" accept=".csv" aria-describedby="pages-help"/>
  </div>
  <small id="pages-help" class="muted">{t('Use the English export, up to 10,000 rows and 1.5 MiB. No sign-in needed. The file stays on this computer.')}</small>
</div>
<div hidden={method !== 'google'}>
  {#if initialized}<GoogleAccount bind:this={account}/>{/if}
</div>
