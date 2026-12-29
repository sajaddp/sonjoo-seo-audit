<script lang="ts">
  import { t } from '../../../workbench/locale.js';

  import type { Snippet } from 'svelte';
  let { children }: { children: Snippet } = $props();
  let dialog: HTMLDialogElement;
  let back: HTMLAnchorElement;
  let href = $state('#crawl-explorer');
  let label = $state('');

  let viewport: HTMLDivElement;

  export function show(returnUrl: string, returnLabel: string) {
    href = returnUrl;
    label = returnLabel;
    if (!dialog.open) dialog.showModal();
    viewport.scrollTop = 0;
  }

  export function close() {
    dialog.close();
  }
</script>

<dialog id="crawl-url-view" bind:this={dialog} aria-label={t('URL details')} closedby="any"
  oncancel={(event) => { event.preventDefault(); back.click(); }}>
  <header class="flex items-center justify-between gap-3">
    <a id="crawl-return" bind:this={back} {href}>{label}</a>
    <button class="icon-button" type="button" aria-label={t('Close')} onclick={() => back.click()}>
      <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor"
        stroke-width="1.7" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18"/></svg>
    </button>
  </header>
  <div class="min-w-0 overflow-auto overscroll-contain" bind:this={viewport}>{@render children()}</div>
</dialog>

<style>
  :global(html:has(#crawl-url-view[open])) { overflow: hidden; }
  #crawl-url-view {
    position: fixed;
    inset: 0;
    margin: 0;
    margin-inline-start: auto;
    border: 0;
    border-radius: 0;
    padding: 0;
    width: min(100%, 34rem);
    max-width: 100%;
    height: 100dvh;
    max-height: 100dvh;
    overflow: hidden;
  }
  dialog[open] { display: grid; grid-template-rows: auto minmax(0, 1fr); }
  dialog::backdrop { background: rgb(0 0 0 / 32%); }
  header { border-block-end: 1px solid var(--line); padding: 8px 14px; }
  a { color: var(--ink); text-decoration: none; font-weight: 620; padding-block: 10px; }
  a:hover { text-decoration: underline; }
  div { scroll-padding-block: 12px; }
</style>
