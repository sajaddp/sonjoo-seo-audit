<script>
  import { safeAddress } from '../../../workbench/core.js';
  import { fieldAddress, fieldObservation } from '../../../workbench/tools.js';
  import { t } from '../../../workbench/locale.js';
  let { address } = $props();
  let device = $state('PHONE');
  let fallback = $state(false);
  let pending = $state(false);
  let output = $state('');

  async function load() {
    pending = true;
    output = t('Checking field data…');
    try {
      const result = await fieldObservation(address, device, fallback);
      const {scope,device:form,address:measured,period,p75} = result.data;
      const date = d => [d.year,d.month,d.day].join('-');
      const metric = (i,unit=' ms') => p75[i] == null ? t('Unavailable') : p75[i] + unit;
      output = (scope === 'no-data' ? t('No field data for {device}', { device: t(form) }) :
        [scope === 'origin' ? t('Origin fallback') : t('Page'), measured, t(form), date(period.firstDate) + ' – ' + date(period.lastDate),
          'LCP ' + metric(0),'INP ' + metric(1),'CLS ' + metric(2,'')].join(' · ')) + ' · ' + t('Retrieved ') + new Date(result.time).toLocaleString();
    } catch (error) { output = error.message; }
    finally { pending = false; }
  }
</script>

{#if safeAddress(address)}
  <details class="investigation-disclosure" oninput={() => output = ''}>
    <summary>{t('CrUX · real-user p75')}</summary>
    <p>{t('Optional. Sends this address and device to Google using SONJOO_CRUX_API_KEY. Separate from lab scores. Cached in this tab for one hour.')}</p>
    <bdi>{fieldAddress(address)}</bdi>
    <label class="field">{t('Device')}
      <select bind:value={device} disabled={pending}><option value="PHONE">{t('PHONE')}</option><option value="DESKTOP">{t('DESKTOP')}</option><option value="TABLET">{t('TABLET')}</option></select>
    </label>
    <label><input type="checkbox" bind:checked={fallback} disabled={pending} /> {t('Try the origin if page data is unavailable')}</label>
    <button type="button" disabled={pending} onclick={load}>{t('Request field data')}</button>
    <p role="status">{output}</p>
  </details>
{/if}
