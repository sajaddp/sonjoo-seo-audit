<script>
  import { t } from '../../../workbench/locale.js';
  let { text } = $props();
  let status = $state('');
  async function copy() {
    try {
      if (!text) return;
      await navigator.clipboard.writeText(text);
      status = t('Copied');
    } catch { status = t('Clipboard unavailable. Select the text and copy manually.'); }
  }
</script>

<div class="row"><button type="button" onclick={copy}>{t('Copy')}</button><span role="status">{status}</span></div>
