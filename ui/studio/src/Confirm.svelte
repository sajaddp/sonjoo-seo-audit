<script module>
  import { mount, unmount } from 'svelte';
  import { api, reportHref } from '../../workbench/core.js';
  import { t } from '../../workbench/locale.js';
  import Confirm from './Confirm.svelte';

  function confirm(props) {
    return new Promise(resolve => {
      const dialog = mount(Confirm, { target: document.querySelector('main'), props: {
        ...props, close: confirmed => { unmount(dialog); resolve(confirmed); },
      } });
    });
  }
  export function confirmDeletion(title, description, label, action) {
    return confirm({ title, description: description+t(' This cannot be undone.'), label, action });
  }
  export async function startAudit(body, endpoint = '/api/runs', signal) {
    const { temporaryRunId } = await api('/api/runs/current');
    if (temporaryRunId && !await confirm({
      temporaryRunId, title: t('Replace the unsaved report?'), label: t('Replace and run'),
      description: t('Starting this audit will replace your temporary report. Save or export it first if you need a copy.'),
    })) return null;
    return api(endpoint, {
      method: 'POST', signal, headers: { 'Content-Type': 'application/json', 'X-Sonjoo-Temporary': temporaryRunId ?? 'none' }, body,
    });
  }
</script>

<script>
  import { onMount, tick } from 'svelte';
  let { temporaryRunId, title, description, label, action, close } = $props();
  const id = $derived(temporaryRunId ? 'replace' : 'delete');
  let dialog, cancel;
  let busy = $state(false), error = $state('');
  onMount(()=>{dialog.showModal();cancel.focus();});
  async function submit() {
    if (!action) { dialog.close('confirm'); return; }
    busy = true;
    error = '';
    try {
      await action();
      dialog.close('confirm');
    } catch (failure) {
      error = failure.message || t('Could not delete the data. Try again.');
      busy = false;
      await tick();
      cancel.focus();
    }
  }
</script>
<dialog class="panel deletion-dialog" aria-labelledby={id+'-title'} aria-describedby={id+'-description'} bind:this={dialog}
  onclose={()=>close(dialog.returnValue==='confirm')} oncancel={event=>{if(busy) event.preventDefault();}}>
  <div class="stack">
    <h2 id={id+'-title'}>{title}</h2><p id={id+'-description'}>{description}</p>
    {#if temporaryRunId}
      <a href={reportHref(temporaryRunId,true)} target="_blank" rel="noopener" onclick={()=>dialog.close()}>{t('Review or export report in a new tab')}</a>
    {:else}<p class="deletion-error" role="alert">{error}</p>{/if}
    <div class="row deletion-dialog-actions">
      <button type="button" disabled={busy} bind:this={cancel} onclick={()=>dialog.close()}>{t('Cancel')}</button>
      <button type="button" class="danger" disabled={busy} onclick={submit}>{busy?t('Deleting…'):label}</button>
    </div>
  </div>
</dialog>
