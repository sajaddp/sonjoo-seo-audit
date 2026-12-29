<script>
  import { t } from '../../../workbench/locale.js';
  import { counted } from '../../../workbench/core.js';
  import { disavow } from '../../../workbench/enrichment.js';
  import { download } from '../../../workbench/tools.js';

  let input = $state('');
  let preview = $state.raw(null);
</script>

<p>{t('Removing legitimate backlinks can harm your rankings. Only paste links you have reviewed. Nothing is submitted.')}</p>
<label class="field">{t('One URL, domain: directive or # comment per line')}
  <textarea rows="6" maxlength="100000" placeholder={'# Reviewed links\nhttps://spam.example/post\ndomain:example.org'}
    bind:value={input} oninput={() => preview = null}></textarea>
</label>
<button type="button" onclick={() => preview = disavow(input)}>{t('Preview disavow.txt')}</button>
<div class="stack" aria-live="polite">
  {#if preview}
    <p>{counted(preview.urls, 'URL')} · {counted(preview.domains, 'domain')}</p>
    {#if preview.invalid.length}<p role="alert">{t('Rejected lines ·')} {preview.invalid.join(', ')}</p>{/if}
    {#if preview.overlap.length}<p>{t('Also covered by a domain ·')} {preview.overlap.join(', ')}</p>{/if}
    {#if !preview.urls && !preview.domains}
      <p>{t('Add at least one valid URL or domain directive to download.')}</p>
    {:else}
      <pre>{preview.text}</pre>
      {#if !preview.invalid.length}
        <button type="button" onclick={() => download('disavow.txt', preview.text)}>{t('Download disavow.txt')}</button>
      {/if}
    {/if}
  {/if}
</div>
