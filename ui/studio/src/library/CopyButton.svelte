<script>
  import { t } from '../../../workbench/locale.js';
  let { text, label = 'Copy' } = $props();
  let status = $state('');
  export function reset() { status = ''; }
  async function copy() {
    try {
      if (!text) return;
      await navigator.clipboard.writeText(text);
      status = t('Copied');
    } catch { status = t('Clipboard unavailable. Select the text and copy manually.'); }
  }
</script>

<div class="row"><button type="button" onclick={copy}>{t(label)}</button><span role="status">{status}</span></div>
