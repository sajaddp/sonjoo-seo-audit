<script>
  import { t } from '../../../workbench/locale.js';
  import { post } from '../../../workbench/enrichment.js';

  let { audit } = $props();
  let sheet = $state('');
  let score = $state(false);
  let issues = $state(false);
  let message = $state('');
  let busy = $state(false);

  async function update(options) {
    busy = true;
    try {
      const data = await post({ action: 'reporting', audit, ...options });
      sheet = data?.sheet ?? '';
      score = !!data?.score;
      issues = !!data?.issues;
      message = data?.status ?? 'Delivery off.';
    } catch (error) { message = error.message; }
    finally { busy = false; }
  }

  function authorize() {
    if (confirm('Send these fields after every scheduled crawl to ' + sheet + '?'))
      update({ authorize: true, sheet, score, issues });
  }
</script>

<summary>{t('Looker Studio · scheduled delivery')}</summary>
<p>{t('After each scheduled crawl, append one row to your Google Sheets tab named Sonjoo. Connect that tab to Looker Studio. Configure the Sheets refresh token on this machine first.')}</p>
<p>{t('Always sent · audit ID, UTC date, scope, measured pages, attempted pages, completion state and scoring version. Additional columns · score, failures, warnings.')}</p>
<label class="field">{t('Destination spreadsheet ID')}<input autocomplete="off" disabled={busy} bind:value={sheet}/></label>
<label><input type="checkbox" disabled={busy} bind:checked={score}/> {t('Include comparable score')}</label>
<label><input type="checkbox" disabled={busy} bind:checked={issues}/> {t('Include issue counts')}</label>
<div class="row">
  <button type="button" disabled={busy} onclick={() => update({})}>{t('Check delivery')}</button>
  <button type="button" disabled={busy} onclick={authorize}>{t('Authorize scheduled uploads')}</button>
  <button type="button" disabled={busy} onclick={() => update({ disable: true })}>{t('Stop uploads')}</button>
</div>
<p role="status">{message}</p>
