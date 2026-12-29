<script>
  import { t } from '../../../workbench/locale.js';
  import CopyButton from './CopyButton.svelte';
  let { row } = $props();
  let title = $derived(row.title || '');
  let description = $derived(row.metaDescription || '');
  let mode = $state('Desktop');
</script>

<section class="stack">
  <p>{t('Approximation only. Search engines may rewrite both fields for each query.')}</p>
  <label class="field">{t('Layout')}<select bind:value={mode}><option value="Desktop">{t('Desktop')}</option><option value="Mobile">{t('Mobile')}</option></select></label>
  <div class={['search-preview', {mobile: mode === 'Mobile'}]}>
    <bdi dir="ltr">{row.url}</bdi>
    <div dir="auto">{title || t('Missing title')}</div>
    <div dir="auto">{description || t('Missing description')}</div>
  </div>
  <label class="field">{t('Proposed title')}<input dir="auto" bind:value={title} /></label>
  <label class="field">{t('Proposed description')}<textarea dir="auto" rows="3" bind:value={description}></textarea></label>
  <div class="row">
    <CopyButton text={title + '\n' + description} />
    <button type="button" onclick={() => { title = row.title || ''; description = row.metaDescription || ''; }}>{t('Reset draft')}</button>
  </div>
  <p>{t('Recorded title ·')} <bdi>{row.title || 'Missing'}</bdi></p>
  <p>{t('Recorded description ·')} <bdi>{row.metaDescription || 'Missing'}</bdi></p>
</section>
