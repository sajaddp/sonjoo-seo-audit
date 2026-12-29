<script>
  import { t } from '../../../workbench/locale.js';
  import { formatDate } from '../../../workbench/core.js';
  let { minutes = $bindable(30), enabled = true, disabled = false, url } = $props();
  const valid = $derived(Number.isInteger(minutes) && minutes >= 15 && minutes <= 720);
</script>
<div class="stack">
  <bdi dir="ltr">{url}</bdi>
  <label class="field lib-field"><span class="label">{t('Interval in minutes (15–720)')}</span>
    <input type="number" min="15" max="720" required {disabled} bind:value={minutes} />
  </label>
  <p class="muted" role="status">
    {#if valid}
      {t('Check noindex and title on the public start URL only. Up to {count} requests per day including robots.txt.', { count: 2 * Math.ceil(1440 / minutes) })}
      {enabled ? t('Next check around {time}', { time: formatDate(new Date(Date.now() + minutes * 60000).toISOString()) })
        : t('First check {count} minutes after resuming', { count: minutes })}
      {t('Keep Sonjoo running. No profile, sign-in or external delivery.')}
    {/if}
  </p>
</div>
