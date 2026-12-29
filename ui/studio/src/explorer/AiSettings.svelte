<script>
  import { onMount } from 'svelte';
  import { t } from '../../../workbench/locale.js';
  import { providers, accountName, lmHelp, planHelp, setupRequest, providerLabel } from './providers.js';

  let section, secret, welcome;
  let provider = $state('ollama');
  let method = $state('account');
  let model = $state('');
  let rate = $state();
  let connection = $state.raw(null);
  let busy = $state(true);
  let status = $state('');
  let account = $state('');
  let accounts = $state(0);
  let checking = $state(false);
  let ready = $state(false);
  let target = $derived(provider === 'chatgpt' && method === 'api' ? 'openai' : provider);
  let token = $derived(provider === 'chatgpt' && method === 'token');
  let signIn = $derived(provider === 'chatgpt' && method === 'account');
  let info = $derived(providers[target]);
  let pricing = $derived(providers[connection?.provider]?.[2]);
  let generation = 0;

  function connectionName() {
    return connection.chatgpt ? accountName(connection.chatgpt.index) : providers[connection.provider][0];
  }

  async function describe() {
    const turn = ++generation;
    secret.value = '';
    accounts = 0;
    account = '';
    status = t('Not connected');
    checking = signIn;
    if (!signIn) return;
    try {
      const count = await setupRequest('prompt-accounts');
      if (turn !== generation) return;
      accounts = count;
      account = count ? 0 : '';
      checking = false;
    } catch (error) {
      if (turn === generation) status = error.message;
    }
  }

  function chooseModel(event) {
    model = event.currentTarget.value;
    rate = model === connection.model ? connection.ratePerMillion : undefined;
    ready = false;
    status = connectionName() + ' · ' + t('Choose a model to finish setup.');
  }

  async function update(action, data) {
    busy = true;
    status = t('Loading…');
    try {
      const response = await setupRequest(action, data);
      if (response?.authorizationUrl) {
        location.assign(response.authorizationUrl);
        return;
      }
      connection = response;
      ready = Boolean(connection?.model);
      if (connection) {
        model = connection.model || (connection.models.length === 1 ? connection.models[0] : '');
        rate = connection.ratePerMillion || undefined;
        status = ready ? t('Ready for review') + ' · ' + connectionName() + ' / ' + connection.model
          : connectionName() + ' · ' + t('Choose a model to finish setup.');
      } else {
        await describe();
      }
    } catch (error) {
      if (action === 'prompt-disconnect') await update('prompt-status');
      status = error.message;
    } finally { busy = false; }
  }

  function submit(event) {
    event.preventDefault();
    if (busy || (!connection && checking)) return;
    if (connection) {
      update('prompt-select', { connectionId: connection.connectionId, model, ratePerMillion: rate ?? null });
    } else {
      const credentials = token ? { accessToken: secret.value.trim() } : signIn
        ? { account: account === '' ? null : account } : { apiKey: secret.value };
      secret.value = '';
      update('prompt-connect', { provider: target, ...credentials });
    }
  }

  onMount(async () => {
    if (location.hash === '#ai') requestAnimationFrame(() => section.scrollIntoView());
    await update('prompt-status');
    const outcome = new URLSearchParams(location.search).get('chatgpt');
    if (!outcome) return;
    history.replaceState(history.state, '', '/settings#ai');
    if (outcome === 'failed' && !connection) {
      provider = 'chatgpt';
      describe();
      status = t('ChatGPT sign-in failed or was cancelled. Check plan access and try again.');
    } else if (outcome === 'welcome' && connection?.chatgpt) welcome.showModal();
  });
</script>

{#snippet usage()}
  {t(planHelp)} <a href="https://chatgpt.com/settings/usage" target="_blank" rel="noopener noreferrer">{t('Manage ChatGPT usage')}</a>
{/snippet}

<section id="ai" aria-labelledby="ai-title" bind:this={section}>
  <div class="stack">
    <h2 id="ai-title">{t('AI settings')}</h2>
    <p>{t('Use Ask AI in a report to discuss its findings. Page text is only needed for content review.')}</p>
    <details class="run-disclosure">
      <summary>{t('AI content review')}</summary>
      <p>{t('Find conflicting answers across pages. Ask “How long do customers have to return an order?” and compare quotes from the product and returns pages.')}</p>
      <ol>
        <li>{t('In “{crawl}”, enable “{save}” before starting.', { crawl: t('Website crawl'), save: t('Save text for content analysis') })}</li>
        <li>{t('In the report, open {pages} → {review} and select the pages to compare.', { pages: t('Pages'), review: t('AI content review') })}</li>
      </ol>
    </details>
    <p><a href="https://sajaddehshiri.ir/sonjoo-seo-audit/ai/mcp/" target="_blank" rel="noopener noreferrer">{t('Run audits from an AI assistant using MCP')}</a></p>
  </div>
  <form class="stack" autocomplete="off" onsubmit={submit}>
    <p role="status">{status}</p>
    <fieldset class="stack" disabled={busy}>
      <div class="stack" hidden={!!connection}>
        <label class="field">{t('Provider')}
          <select value={provider} onchange={event => { provider = event.currentTarget.value; method = 'account'; describe(); }}>
            {#each Object.keys(providers).filter(value => value !== 'openai') as value}
              <option {value}>{providerLabel(value)}</option>
            {/each}
          </select>
        </label>
        <label class="field" hidden={provider !== 'chatgpt'}>{t('Connection method')}
          <select value={method} onchange={event => { method = event.currentTarget.value; describe(); }}>
            <option value="account">{t('Sign in with ChatGPT')}</option>
            <option value="token">{t('ChatGPT access token')}</option>
            <option value="api">{t('OpenAI API key (separate billing)')}</option>
          </select>
        </label>
        <label class="field" hidden={!info[2] && !token}>
          <span>{t(token ? 'ChatGPT access token' : 'API key')}</span>
          <input type="password" dir="ltr" spellcheck="false" autocomplete="off" bind:this={secret}
            maxlength={token ? 16384 : 4096} required={token} disabled={!!connection || (!info[2] && !token)}/>
        </label>
        <label class="field" hidden={!accounts}>ChatGPT
          <select bind:value={account}>
            {#each Array(accounts) as _, i}<option value={i}>{accountName(i)}</option>{/each}
            <option value="">{t('Use another ChatGPT account')}</option>
          </select>
        </label>
        <p class="muted">
          {#if provider === 'lmstudio'}{t(lmHelp)}
          {:else if token}
            {t('Enter a short-lived OAuth token authorized for ChatGPT plan usage. If you have no token, choose “{signIn}”. Never enter a browser cookie or refresh token.', { signIn: t('Sign in with ChatGPT') })}
          {:else if signIn}{t(planHelp)}
          {:else}
            <a href={info[1]} target="_blank" rel="noopener noreferrer">{provider === 'ollama' ? t('Download Ollama') : t('Get API key for {provider}', { provider: info[0] })}</a> ·
            {t(provider === 'ollama' ? 'Start Ollama with cloud features off and install a local model. No API key needed.'
              : 'Paste your API key or leave blank to use a server key. Sonjoo keeps it in memory until you disconnect or quit.')}
          {/if}
        </p>
        <div class="row"><button type="submit" class="button primary" disabled={checking || !!connection}>{t(signIn ? 'Continue with ChatGPT' : 'Connect')}</button></div>
      </div>
      {#if connection}
        <div class="stack">
          {#if connection.provider === 'chatgpt'}<p>{@render usage()}</p>{/if}
          <label class="field">{t('Model')}
            <select dir="ltr" required value={model} onchange={chooseModel}>
              <option value="">{t('Choose a model')}</option>
              {#each connection.models as id}<option value={id}>{connection.chatgpt?.labels?.[id] || id}</option>{/each}
            </select>
          </label>
          <div class="stack" hidden={!pricing}>
            <label class="field">{t('USD per million tokens')}<input type="number" min="1" max="100000" required disabled={!pricing} bind:value={rate}/></label>
            <p class="muted">{t('Enter the higher input or output price, rounded up. This is a spending estimate, not a billing guarantee.')}
              <a href={pricing} target="_blank" rel="noopener noreferrer">{t('Model pricing')}</a>
            </p>
          </div>
          <div class="row">
            <button type="submit" class="button primary">{t('Use this model')}</button>
            <button type="button" onclick={() => update('prompt-disconnect')}>{t('Disconnect')}</button>
          </div>
        </div>
      {/if}
    </fieldset>
    {#if ready}
      <div class="stack">
        <p>{t('Open a report and choose Ask AI. If it’s already open, select Refresh connection.')}</p>
        <div class="row"><a href="/history" class="button">{t('Browse reports')}</a><a href="/run?mode=crawl">{t('New audit')}</a></div>
      </div>
    {/if}
  </form>
  <dialog class="panel deletion-dialog" aria-label="ChatGPT" bind:this={welcome}>
    <p>{@render usage()}</p>
    <button type="button" onclick={() => welcome.close()}>{t('Got it')}</button>
  </dialog>
</section>
