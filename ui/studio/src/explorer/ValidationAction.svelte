<script module>
  import { language, t } from '../../../workbench/locale.js';

  export function planScope(plan) {
    if (plan.scope === 'site-crawl') return t('Website crawl');
    return plan.urlCount === 1 ? t('1 selected URL') : t('{count} selected URLs', { count: number.format(plan.urlCount ?? 0) });
  }

  const number = new Intl.NumberFormat(language);
</script>

<script>
  import { tick, onDestroy } from 'svelte';
  import { startAudit } from '../Confirm.svelte';
  import { api } from '../../../workbench/core.js';

  let { context, selection, hint, label = t('Validate fix'), name = label } = $props();
  let disclosure = $state(), retry = $state(), trigger = $state(), start = $state(), controller;
  let plan = $state.raw(null);
  let loading = $state(false);
  let starting = $state(false);
  let error = $state('');
  let canRetry = $state(false);
  let conflict = $state(false);
  let endpoint = $derived(context.base + '/validation');
  let urls = $derived(plan?.urls?.slice(0, 5) ?? []);

  onDestroy(() => controller?.abort());

  async function loadPlan(focus = false) {
    if (loading || plan || context.retained || !disclosure.open) return;
    loading = true;
    canRetry = false;
    error = '';
    controller = new AbortController();
    try {
      const result = await api(endpoint + '?' + new URLSearchParams(selection), { signal: controller.signal });
      if (!disclosure?.isConnected) return;
      plan = result;
      await tick();
      if (focus && disclosure?.open) start.focus();
    } catch (failure) {
      if (!disclosure?.isConnected) return;
      error = failure.message || t('The validation scope could not be loaded.');
      canRetry = failure.status == null || failure.status >= 500 || failure.status === 429;
      await tick();
      if (disclosure?.open && document.activeElement === document.body) (canRetry ? retry : trigger).focus();
    } finally { loading = false; }
  }

  async function validate() {
    if (starting || !plan) return;
    starting = true;
    conflict = false;
    error = '';
    try {
      const started = await startAudit(JSON.stringify(selection), endpoint);
      if (started) location.assign('/activity?' + new URLSearchParams({ run: started.runId, open: 'report' }));
    } catch (failure) {
      error = failure.message || t('Validation could not be started.');
      conflict = failure.status === 409;
    } finally { starting = false; }
  }
</script>

{#if !context.result.extras?.fixValidation}
  <details class="report-disclosure validation-action" bind:this={disclosure} ontoggle={() => loadPlan()}>
    <summary bind:this={trigger} aria-label={name}>{label}</summary>
    {#if hint}<p class="muted">{hint}</p>{/if}
    <div class="validation-action-body">
      {#if context.retained}
        <p>{t('Save this report to keep the original evidence for validation.')}</p>
        <button type="button" class="button" onclick={() => document.getElementById('save-audit-report')?.focus()}>{t('Go to Save report')}</button>
      {:else}
        {#if plan}
          <div class="validation-preview">
            <p><strong>{planScope(plan)}</strong></p>
            {#if plan.reason}<p>{plan.reason}</p>{/if}
            {#if plan.scope === 'site-crawl' && Number.isFinite(plan.pageLimit)}
              <p class="muted">{t('Page limit: {limit}', { limit: number.format(plan.pageLimit) })}</p>
            {/if}
            {#if plan.coverageNote}<p class="validation-coverage">{plan.coverageNote}</p>{/if}
            {#if urls.length}
              <details>
                <summary>{t(plan.scope === 'site-crawl' ? 'Affected URLs in the original audit' : 'URLs in scope')}</summary>
                <ul>{#each urls as url}<li dir="ltr">{url}</li>{/each}</ul>
                {#if plan.urlCount > urls.length}<p>{t('{count} more URLs', { count: number.format(plan.urlCount - urls.length) })}</p>{/if}
              </details>
            {/if}
          </div>
          <button type="button" class="button primary" bind:this={start} aria-disabled={starting} onclick={validate}>{t('Start validation')}</button>
        {/if}
        <p class="validation-feedback" role="status">{loading ? t('Checking the original audit…') : starting ? t('Starting validation…') : ''}</p>
        <p class="validation-error" role="alert">{error}{#if conflict} <a href="/activity">{t('Open Activity')}</a>{/if}</p>
        {#if canRetry}<button type="button" class="button" bind:this={retry} onclick={() => loadPlan(true)}>{t('Retry loading scope')}</button>{/if}
      {/if}
    </div>
  </details>
{/if}
