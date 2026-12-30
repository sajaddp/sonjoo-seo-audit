<script>
  import { onMount, tick, untrack } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { language, t } from '../../../workbench/locale.js';
  import { api, counted } from '../../../workbench/core.js';
  import Icon from '../Icon.svelte';
  import MetricHistory from './MetricHistory.svelte';
  import Coverage from './Coverage.svelte';
  import Severity from './Severity.svelte';
  import SummaryEvidence from './SummaryEvidence.svelte';
  import Ask from './Ask.svelte';
  import Overview from './Overview.svelte';
  import Priorities from './Priorities.svelte';
  import { statusLabels } from './rules.js';

  const score = new Intl.NumberFormat(language, { maximumFractionDigits: 20 });
  const bound = new Intl.NumberFormat(language, { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  function browserNotice(text) {
    const parts = /^(.+?) Usable browser evidence for (\d+) of (\d+) pages\. JavaScript and page speed checks may be incomplete\. (.+)$/.exec(text);
    if (!parts || language === 'en') return text;
    const [, reason, usable, total, action] = parts;
    const coverage = t('Usable browser evidence for {usable} of {total} pages. JavaScript and page speed checks may be incomplete.', {
      usable: Number(usable).toLocaleString(language), total: Number(total).toLocaleString(language),
    });
    return [t(reason), coverage, t(action)].join(' ');
  }

  let props = $props();
  const { context, setup, settings, scope, widgets, answer, chatSummary, pages, attempted, result, bounds, lowerScore, count, status, offer, broken } = untrack(() => props);
  let history = $state.raw([]), historyError = $state(false);
  const controller = new AbortController();
  async function loadHistory() {
    historyError = false;
    try {
      history = await api(context.base+'/crawl-metrics', {signal:controller.signal});
    } catch {
      if (!controller.signal.aborted) historyError = true;
    }
  }
  onMount(() => {
    if (!context.retained && !result.extras?.fixValidation && context.audit?.source !== 'validation') loadHistory();
    return () => controller.abort();
  });
  const { mobile, browser } = result.coverage ?? {};
  const gap = result.coverage?.failed ?? result.coverage?.notFetched;
  const key = 'sonjoo.summary.layout';
  const defaults = Object.keys(widgets);
  let order = $state(defaults.slice());
  const hidden = new SvelteSet();
  let feedback = $state('');
  let list, layout;
  try {
    const saved = JSON.parse(localStorage.getItem(key));
    if (Array.isArray(saved?.order) && Array.isArray(saved.hidden)) {
      order = [...new Set([...saved.order.filter(id => defaults.includes(id)), ...defaults])];
      for (const id of saved.hidden) if (defaults.includes(id)) hidden.add(id);
    }
  } catch { /* The standard layout also works without storage. */ }

  function save(message,reset=false) {
    feedback = message;
    try {
      if (reset) localStorage.removeItem(key);
      else localStorage.setItem(key,JSON.stringify({order,hidden:[...hidden]}));
    } catch { feedback = t('Layout changed for this page only. Browser storage unavailable.'); }
  }
  function toggle(id,label) {
    if (hidden.has(id)) hidden.delete(id);
    else hidden.add(id);
    save(t(hidden.has(id)?'{label} hidden.':'{label} added.', {label}));
  }
  async function move(index,delta,label) {
    const target = index + delta;
    order.splice(target,0,...order.splice(index,1));
    save(t('{label} moved to position {position}.',{label,position:target+1}));
    await tick();
    const row = list.children[target];
    const next = row.querySelectorAll('button')[delta<0?0:1];
    (next.disabled ? row.querySelector('button:enabled') : next).focus();
  }
  function reset() {
    order = defaults.slice();
    hidden.clear();
    save(t('Default layout restored.'),true);
  }
  const supportKey = 'sonjoo-donation-prompt';
  let support = $state(false);
  let error = $state(false);
  if (offer && !hidden.has('repairs')) {
    try {
      const next = localStorage.getItem(supportKey);
      if (next !== 'never' && !(Number(next) > Date.now())) {
        localStorage.setItem(supportKey,String(Date.now()+30*24*60*60*1000));
        support = true;
      }
    } catch { /* A reminder needs persistent preferences. */ }
  }
  function dismiss(permanent) {
    if (permanent) {
      try { localStorage.setItem(supportKey,'never'); }
      catch { error = true; return; }
    }
    support = false;
    layout.querySelector('.report-triage h3')?.focus();
  }
</script>

<h2 tabindex="-1" class="sr-only">{t('Summary')}</h2>
<details class="report-disclosure">
  <summary>{t('Customize summary')}</summary>
  <p class="muted">{t('Show or move sections across reports in this browser. Exports stay the same.')}</p>
  <ol class="summary-options" bind:this={list}>
    {#each order as id,index (id)}
      {const label = $derived(widgets[id][0])}
      <li><label><input type="checkbox" checked={!hidden.has(id)} aria-label={t('Show {label}',{label})} onchange={()=>toggle(id,label)}/>
        <span>{label}{#if !widgets[id][1]}<small class="muted">{t('Unavailable in this audit')}</small>{/if}</span></label>
        {#each [-1,1] as delta}
          <button class="button" disabled={index+delta < 0 || index+delta >= order.length}
            aria-label={t(delta<0?'Move {label} up':'Move {label} down',{label})} onclick={()=>move(index,delta,label)}>{t(delta<0?'Up':'Down')}</button>
        {/each}
      </li>
    {/each}
  </ol>
  <div class="row"><button class="button" onclick={reset}>{t('Reset layout')}</button><p class="muted" role="status">{feedback}</p></div>
</details>
{#if historyError}
  <p role="status">{t('History unavailable')} <button class="inline-action" onclick={loadHistory}>{t('Retry')}</button></p>
{/if}
<div class="summary-layout" bind:this={layout}>
  {#each order as id (id)}
    {const data = $derived(widgets[id][1])}
    {#if data && (!hidden.has(id) || id === 'repairs')}
      {#if id === 'score'}
        <section class="report-snapshot" data-widget={id}>
          <Overview {...data}/>
          <MetricHistory {history} metric="checked"/>
          <details class="report-disclosure">
            <summary>{t('Score details')}</summary>
            <p class="muted">{t('Audit health reflects the severity and reach of issues. The score uses weighted checks.')}</p>
            {#if data.score != null}
              <strong class="block">{t(data.minimum ? 'Minimum audit score' : 'Audit score')} · <bdi dir="ltr">{data.minimum ? bound.format(data.score) : score.format(data.score)} / {score.format(100)}</bdi></strong>
              {#if !data.minimum}
                <meter class="sr-only" min="0" max="100" value={Number(data.score)} aria-label={t('Audit score')}></meter>
              {/if}
            {:else}
              <strong>{t(data.insufficient ? 'Insufficient evidence' : 'No score')}</strong>
            {/if}
            {#if data.insufficient}
              <p class="muted">{t(result.scoreReliability?.restrictedRuleSelection
                ? 'Only selected checks ran. Run all checks to assess the site.'
                : 'Some measurements are missing. Review the findings before comparing scores.')}</p>
            {:else if lowerScore != null && bounds.lower !== bounds.upper}
              <strong class="block">{t('Estimated range')} <bdi dir="ltr">{bound.format(bounds.lower)}–{bound.format(bounds.upper)} / {score.format(100)}</bdi>.</strong>
              <p class="muted">{t('Missing measurements may raise the minimum score.')}</p>
            {/if}
            {#if data.subset != null}
              <p><span>{t('Provisional measured subset')}</span> · <bdi dir="ltr">{score.format(data.subset)} / {score.format(100)}</bdi></p>
            {/if}
            <div class="row">
              {#each ['not-measured','unknown-applicability'] as outcome}
                {#if count(outcome)}<a href={'#report-findings?status='+outcome}>{t(statusLabels[outcome])} ({count(outcome).toLocaleString(language)})</a>{/if}
              {/each}
            </div>
          </details>
          {#if mobile?.enabled}
            <p class="report-snapshot-note">{t('Mobile: {eligible} eligible pages · {attempted} attempts · {usable} usable · {failed} failed · {skipped} skipped',mobile)}
              {#if mobile.skipped>0} {t('(limit: {budget}, deadline: {deadline}, unavailable: {unavailable})',mobile.skippedByReason)}{/if}</p>
          {/if}
          {#if browser?.notice}<p class="report-snapshot-note">{browserNotice(browser.notice)}{#if browser.state === 'partial'}{' '}<a href="#report-findings">{t('Review all checks')}</a>{/if}</p>{/if}
          {#if status}<p class="report-snapshot-note">{Number.isFinite(attempted) && Number.isFinite(pages) ? t('{pages} of {attempted} attempted pages were checked.', { pages: pages.toLocaleString(language), attempted: attempted.toLocaleString(language) })
            : Number.isFinite(gap) ? t('{count} pages could not be checked.', { count: gap.toLocaleString(language) }) : t(status)}</p>{/if}
        </section>
      {:else if id === 'repairs'}
        {#if !hidden.has(id)}
          <section class="report-summary-block report-triage" data-widget={id}><Priorities {...data}/></section>
        {/if}
        <section class="report-ask"><Ask {answer} {chatSummary} ruleHref={context.ruleHref}/></section>
        {#if support && !hidden.has(id)}
          <aside class="report-support" aria-labelledby="support-title">
            <div><h2 id="support-title">{t('You just audited {pages} for free!', { pages: counted(pages, 'page') })}</h2>
              <p>{t('Professional SEO crawlers can cost over $200 a year. Help keep Sonjoo free and open source.')}</p>
              <p>{t('Join other supporters and')} <strong>{t('donate $1 today')}</strong> {t('from your wallet.')}</p>
            </div>
            <div class="support-actions"><a href="/donate" class="button primary"><Icon name="heart" size={18}/>{t('Donate to Sonjoo')}</a>
              <div><button class="button" onclick={()=>dismiss(false)}>{t('Maybe later')}</button><button class="button" onclick={()=>dismiss(true)}>{t('Don’t show again')}</button></div>
            </div>
            {#if error}<p role="alert">{t('Could not save this preference. Choose “Maybe later” to dismiss this message.')}</p>{/if}
          </aside>
        {/if}
      {:else if id === 'http' || id === 'indexability'}
        <section class="report-summary-block" data-widget={id}>
          <h3>{widgets[id][0]}</h3>
          <p class="muted">{counted(data.total,'inventory URL')}{id==='http'?' · '+t('Initial response'):''}</p>
          <MetricHistory {history} metric={id}/>
          {#each data.buckets as [key,label]}
            <a class="inventory-bucket" href={'#crawl-explorer?'+new URLSearchParams({[data.key]:key})}>
              <span>{label}</span><span class="bucket-track" aria-hidden="true"><span class="bucket-line" data-value={key} style:width={100*data.values[key]/data.total+'%'}></span></span>
              <strong>{data.values[key].toLocaleString()}</strong><Icon name="chevron" size={14}/>
            </a>
          {/each}
          {#if id==='http' && data.values.none}<p class="muted">{t('A link check can record a response even if the page itself was not crawled.')}
            {#if broken} <a href="#finding-links-broken-internal">{t('Review broken links')}</a>{/if}</p>{/if}
        </section>
      {:else}
        <div class="report-summary-column" data-widget={id}>
          {#if id === 'coverage'}<Coverage {...data}/>
          {:else if id === 'severity'}<Severity {...data}/>{/if}
        </div>
      {/if}
    {/if}
  {/each}
  {#if hidden.has('coverage') && widgets.coverage[1]}
    <details class="report-disclosure"><summary>{t('Review rule coverage')}</summary>
      <div class="report-summary-column"><Coverage {...widgets.coverage[1]}/></div>
    </details>
  {/if}
</div>
<SummaryEvidence {context} {setup} {settings} {scope}/>
