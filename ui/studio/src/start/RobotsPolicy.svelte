<script>
  import { onMount, untrack } from 'svelte';
  import { api, getInfo } from '../../../workbench/core.js';
  import { t } from '../../../workbench/locale.js';

  let { site, agent, address, text = $bindable(), authorized = $bindable() } = $props();
  let proposal, download;
  let original = $state('');
  let unavailable = $state(false);
  let template = $state('');
  let directive = $state('User-agent');
  let value = $state('');
  let testUrl = $state(untrack(() => address));
  let testProfile = $state('');
  let profiles = $state.raw({});
  let failed = $state(false);
  let copied = $state('');
  let busy = $state(false);
  let result = $state('');
  let compared = $state('');
  let warning = $state('');
  const templates = [
    ['Start blank',''], ['Copy original with comments','original'], ['Allow all crawlers','User-agent: *\nAllow: /'],
    ['Block all crawlers','User-agent: *\nDisallow: /'],
    ['Restrict a folder for one crawler','User-agent: Googlebot\nDisallow: /private/\nAllow: /private/help/'],
  ];
  const payload = $derived(JSON.stringify({ url: testUrl.trim(), original: unavailable ? null : original, simulated: text,
    agent: testProfile || agent.trim() || undefined }));
  const advice = $derived.by(() => {
    const blocks = /^\s*disallow:\s*\/(?:\*)?\s*(?:#.*)?$/im.test(text);
    const lines = text.split(/\r?\n/).map(line => line.split('#')[0].trim());
    const allowed = new Set(lines.filter(line => /^allow:/i.test(line)).map(line => line.slice(6).trim()));
    const conflicts = lines.some(line => /^disallow:/i.test(line) && allowed.has(line.slice(9).trim()));
    return [blocks && 'Review broad blocks before export.', conflicts && 'Allow and Disallow use the same path. Check group scope.'].filter(Boolean).join(' ');
  });

  onMount(() => {
    getInfo().then(info => profiles = info.robotsProfiles ?? {}).catch(() => failed = true);
  });

  function change(next) {
    text = next;
    copied = warning = '';
  }

  function apply() {
    if (template == null || (template === 'original' && unavailable)) {
      warning = 'Choose an available template.';
      return;
    }
    if (!text || confirm('Replace the proposal, including its comments and custom directives?')) {
      change(template === 'original' ? original : template);
    }
  }

  function append() {
    const next = value.trim();
    if (directive === 'Sitemap' && (!/^https?:\/\/[^\s/]/i.test(next) || !URL.canParse(next) || /\s/.test(next))) {
      warning = 'Enter an absolute sitemap URL.';
      return;
    }
    change(text + (text && !text.endsWith('\n') ? '\n' : '') + (directive === 'Comment' ? '# ' : directive + ': ') + next + '\n');
  }

  async function copy() {
    try { await navigator.clipboard.writeText(text); copied = t('Copied'); }
    catch { proposal.select(); copied = 'Clipboard unavailable. Copy the selected text manually.'; }
  }

  function save() {
    const url = URL.createObjectURL(new Blob([text], { type: 'text/plain' }));
    download.href = url;
    download.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function compare() {
    busy = true;
    result = '';
    compared = payload;
    try {
      const evidence = await api('/api/robots/compare', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: compared });
      const decision = row => row.state === 'unavailable' ? t('Unavailable') : [row.state, 'group ' + (row.matchedGroup ?? 'none'),
        row.directive ? row.directive.name + ' ' + row.directive.value + ' (line ' + row.directive.line + ')' : 'no matching directive'].join(' · ');
      result = ['Original · ' + decision(evidence.original), 'Simulated · ' + decision(evidence.simulated)].join('\n');
    } catch (error) { result = error.message; }
    finally { busy = false; }
  }
</script>

<details class="run-disclosure profile-disclosure">
  <summary><span>{t('Local robots.txt simulation')}</span></summary>
  <div class="run-disclosure-body profile-section">
    <label class="field profile-field"><span class="label">{t('Original policy for comparison')}</span>
      <textarea rows="2" spellcheck="false" disabled={unavailable} bind:value={original}></textarea>
      <small class="muted">{t('Paste a local copy. The comparison does not contact the site.')}</small>
    </label>
    <label class="run-toggle">
      <input type="checkbox" bind:checked={unavailable} onchange={event => { if (event.currentTarget.checked && template === 'original') template = null; }} />
      <strong>{t('Original policy unavailable')}</strong>
    </label>
    <div class="stack">
      <label class="field profile-field"><span class="label">{t('Start from')}</span>
        <select bind:value={template}>
          {#each templates as [label, policy]}<option value={policy} disabled={policy === 'original' && unavailable}>{label}</option>{/each}
        </select>
      </label>
      <button type="button" class="button" onclick={apply}>{t('Apply template')}</button>
      <label class="field profile-field"><span class="label">{t('Directive')}</span>
        <select bind:value={directive}>
          {#each ['User-agent','Allow','Disallow','Sitemap','Comment'] as item}<option>{item}</option>{/each}
        </select>
      </label>
      <label class="field profile-field"><span class="label">{t('Value')}</span><input placeholder={t('* or a path starting with /')} bind:value /></label>
      <button type="button" class="button" onclick={append}>{t('Append line')}</button>
    </div>
    <label class="field profile-field"><span class="label">{t('Simulated policy')}</span>
      <textarea rows="5" spellcheck="false" bind:this={proposal} value={text} oninput={event => change(event.currentTarget.value)}></textarea>
      <small class="muted">{t('An empty policy permits all paths. Only an authorized simulation is saved. The live file is never edited.')}</small>
    </label>
    <p role="status">{warning || advice}</p>
    <div class="row">
      <button type="button" class="button" onclick={copy}>{t('Copy robots.txt')}</button>
      <button type="button" class="button" onclick={save}>{t('Download robots.txt')}</button>
      <a hidden bind:this={download} href="about:blank" download="robots.txt">robots.txt</a>
      <span role="status">{copied}</span>
    </div>
    <label class="field profile-field"><span class="label">{t('Test crawler')}</span>
      <select disabled={failed} bind:value={testProfile}>
        <option value="">{t('Use profile user agent')}</option>
        {#each Object.entries(profiles) as [token, name]}<option value={token}>{name} · {token}</option>{/each}
      </select>
    </label>
    <label class="field profile-field"><span class="label">{t('URL to test')}</span><input type="text" maxlength="2048" bind:value={testUrl} /></label>
    <button type="button" class="button" disabled={busy} onclick={compare}>{t('Compare local policies')}</button>
    <pre role="status" hidden={!result || compared !== payload}>{result}</pre>
    <label class="run-toggle"><input type="checkbox" bind:checked={authorized} />
      <strong>{t('I authorize this local policy for linked crawls of')} {new URL(site).origin}</strong></label>
  </div>
</details>
