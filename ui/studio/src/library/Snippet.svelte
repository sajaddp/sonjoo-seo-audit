<script>
  import CopyButton from './CopyButton.svelte';
  let { row } = $props();
  let title = $derived(row.title || '');
  let description = $derived(row.metaDescription || '');
  let mode = $state('Desktop');
</script>

<section class="stack">
  <p>Approximation only. Search engines may rewrite both fields for each query.</p>
  <label class="field">Layout<select bind:value={mode}><option>Desktop</option><option>Mobile</option></select></label>
  <div class={['search-preview', {mobile: mode === 'Mobile'}]}>
    <bdi>{row.url}</bdi>
    <div dir="auto">{title || 'Missing title'}</div>
    <div dir="auto">{description || 'Missing description'}</div>
  </div>
  <label class="field">Proposed title<input dir="auto" bind:value={title} /></label>
  <label class="field">Proposed description<textarea dir="auto" rows="3" bind:value={description}></textarea></label>
  <div class="row">
    <CopyButton text={title + '\n' + description} />
    <button type="button" onclick={() => { title = row.title || ''; description = row.metaDescription || ''; }}>Reset draft</button>
  </div>
  <p>Recorded title · <bdi>{row.title || 'Missing'}</bdi></p>
  <p>Recorded description · <bdi>{row.metaDescription || 'Missing'}</bdi></p>
</section>
