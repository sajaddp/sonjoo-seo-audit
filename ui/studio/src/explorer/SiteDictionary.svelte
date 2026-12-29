<script>
  import { untrack } from 'svelte';
  import { safeAddress } from '../../../workbench/core.js';
  import { download } from '../../../workbench/tools.js';
  import { isolateLtr, t } from '../../../workbench/locale.js';
  import Icon from '../Icon.svelte';

  let { address, invalidate } = $props();
  const site = untrack(() => safeAddress(address));
  const host = site ? new URL(site).hostname : '';
  const key = 'sonjoo.editorial.' + host;
  const languages = { en: 'English', fa: 'Persian', pt: 'Portuguese', ar: 'Arabic', es: 'Spanish', tr: 'Turkish', ru: 'Russian' };
  let language = $state('en');
  let words = {};
  let message = $state('');
  let terms = $state('');
  let revision = 0;

  function read() {
    const saved = JSON.parse(localStorage.getItem(key) || '{}');
    return Object.fromEntries(Object.keys(languages).map(lang => [lang, saved[lang]])
      .filter(([, list]) => Array.isArray(list) && list.every(word => typeof word === 'string')));
  }

  function load() {
    revision++;
    terms = (words[language] || []).join('\n');
    message = '';
  }
  try { words = read(); load(); }
  catch { message = t('Cannot load this browser’s dictionary.'); }

  export function current() {
    return { host, words };
  }

  function save(remove) {
    const list = remove ? [] : [...new Set(terms.split(/[,\s]+/u).filter(Boolean))];
    if (list.length > 200 || list.some(term => !/^[\p{L}\p{M}\p{N}\u200c]{1,64}$/u.test(term))) {
      message = t('Use up to 200 individual words, each up to 64 characters.');
      return;
    }
    try {
      const next = read();
      if (list.length) next[language] = list;
      else {
        if (next[language]?.length && !confirm(t('Remove the {language} dictionary for {host}?', {
          language: t(languages[language]), host: isolateLtr(host),
        }))) { load(); return; }
        delete next[language];
      }
      const json = JSON.stringify(next);
      if (new Blob([json]).size > 32768) { message = t('Limit site dictionaries to 32 KiB.'); return; }
      if (Object.keys(next).length) localStorage.setItem(key, json);
      else localStorage.removeItem(key);
      words = next;
      load();
      invalidate();
      message = list.length ? t('Saved words · {count}', { count: list.length }) : t('Dictionary removed for this language.');
    } catch { message = t('Cannot save in this browser.'); }
  }

  async function importWords({ currentTarget }) {
    const selected = currentTarget.files[0];
    if (!selected) return;
    currentTarget.value = '';
    const pending = ++revision;
    if (selected.size > 32768) { message = t('Choose a text file up to 32 KiB.'); return; }
    try {
      const imported = await selected.text();
      if (pending === revision) {
        terms = imported;
        message = t('Check the words, then save to replace this language’s list.');
      }
    } catch { if (pending === revision) message = t('Cannot read this text file.'); }
  }
</script>

{#if host}
  <details class="investigation-disclosure">
    <summary><span>{t('Site dictionary')} · <bdi dir="ltr">{host}</bdi></span><Icon name="chevronDown" size={15}/></summary>
    <div class="investigation-disclosure-body">
      <div class="stack">
        <small>{t('Saved in this browser for this host and language. Enter one word per line.')}</small>
        <div class="investigation-filter-fields">
          <div class="field investigation-field">
            <label for="dictionary-language">{t('Dictionary language')}</label>
            <select id="dictionary-language" bind:value={language} onchange={load}>
              {#each Object.entries(languages) as [id, label]}<option value={id}>{t(label)}</option>{/each}
            </select>
          </div>
          <div class="field investigation-field">
            <label for="dictionary-import">{t('Import text file')}</label>
            <input id="dictionary-import" type="file" accept=".txt,text/plain" onchange={importWords}/>
          </div>
        </div>
        <div class="field investigation-field">
          <label for="dictionary-words">{t('Accepted words')}</label>
          <textarea id="dictionary-words" dir="auto" rows="3" spellcheck="false" bind:value={terms} oninput={() => revision++}></textarea>
        </div>
        <div class="row">
          <button type="button" onclick={() => save(false)}>{t('Save words')}</button>
          <button type="button" onclick={() => download(host + '-' + language + '.txt', terms)}>{t('Export words')}</button>
          <button type="button" onclick={() => save(true)}>{t('Remove dictionary')}</button>
        </div>
        <small role="status">{message}</small>
      </div>
    </div>
  </details>
{/if}
