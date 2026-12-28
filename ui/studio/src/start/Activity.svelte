<script>
  import { onMount, tick, flushSync, untrack } from 'svelte';
  import CollectionDetails from './CollectionDetails.svelte';
  import { api, formatDate, reportHref } from '../../../workbench/core.js';
  import { subscribeRun } from '../../../workbench/live.js';
  import { t } from '../../../workbench/locale.js';
  import CrawlReviewResults from "../explorer/CrawlReviewResults.svelte";
  import Icon from '../Icon.svelte';
  import SiteMark from '../SiteMark.svelte';
  import RunProgress from './RunProgress.svelte';
  import DataTable from './DataTable.svelte';

  let { url } = $props();
  const requestedId = untrack(() => url.searchParams.get('run'));
  const byId = /^\d{4}-\d{2}-\d{2}-[a-z0-9]{1,12}$/.test(requestedId ?? '');
  const openOnCompletion = byId && untrack(() => url.searchParams.get('open') === 'report');
  const RETENTION_MS = 15 * 60 * 1000;
  function completedReportHref(run) {
    return reportHref(run.auditId ?? run.runId, !run.auditId) + (run.source === 'validation' ? '#fix-validation' : '');
  }

  function rememberCompletedReport(run, path) {
    if (run.source === 'schedule' || run.source === 'validation') return;
    try { sessionStorage.setItem('sonjoo-completed-report', path.split('#')[0]); } catch { /* Optional display state. */ }
  }

  function setupHref(id) {
    return id ? `/run?${new URLSearchParams({ resumeRun: id })}` : '/run';
  }

  const preparingReport = 'Preparing the report…';

  function resourceLines(sample) {
    if (!sample) return [];
    const { cpu, memory: mem } = sample;
    const lines = [];
    if (Number.isFinite(cpu.sonjooPercent)) {
      const readings = [['Sonjoo', cpu.sonjooPercent], [t('Browser'), cpu.browserPercent], [t('Combined'), cpu.combinedPercent]]
        .filter(([, value]) => Number.isFinite(value)).map(([name, value]) => name + ' ' + value + '%');
      lines.push('CPU · ' + readings.join(' · ') + ' · ' + t('100% per core'));
    }
    if (Number.isFinite(mem.processBytes)) {
      const size = n => (n / 2 ** 20).toLocaleString(undefined, { maximumFractionDigits: 1 }) + ' MiB';
      const policy = mem.policy === 'custom' ? t('Custom maximum ') + mem.maximumBytes / 2 ** 30 + ' GiB' : t('Automatic');
      const peak = Number.isFinite(mem.peakSampledBytes) ? ' · ' + t('Sampled peak ') + size(mem.peakSampledBytes) : '';
      lines.push('Sonjoo ' + mem.accounting + ' ' + size(mem.processBytes) + peak + ' · ' + t('Browser memory excluded'),
        t('Memory budget · ') + policy + ' · ' + t('{reserved} reserved of {effective}', { reserved: size(mem.reservedBytes), effective: size(mem.effectiveBytes) })
        + (mem.reductionPending ? ' · ' + t('Target ') + size(mem.targetBytes) : ''));
      if (mem.reductionPending) lines.push(t('Budget reduction pending until live reservations fit the target.'));
    }
    return lines;
  }

  function displayProgress(run) {
    if (run.activity) return run.activity;
    if (run.phase === 'crawling') {
      if (run.crawlEvent?.event === 'waiting') {
        const seconds = Math.ceil((run.crawlEvent.waitMs ?? 0) / 1000);
        return `Retry scheduled in ${seconds}s after HTTP ${run.crawlEvent.status}.`;
      }
      return 'Collecting URLs and fetching pages…';
    }
    return t('Running SEO checks…');
  }

  const terminal = {
    complete: [t('Audit complete'), t('Report ready')],
    cancelled: [t('Audit cancelled'), t('Cancelled')],
    error: [t('Audit failed'), t('Failed')],
  };
  const validationTerminal = {
    complete: [t('Validation complete'), t('Report ready')],
    cancelled: [t('Validation cancelled'), 'Cancelled'],
    error: [t('Validation inconclusive'), 'Inconclusive'],
  };

  let run = $state.raw(null);
  let empty = $state.raw(null);
  let expired = $state(false);
  let cancellation = $state(false);
  let feedback = $state('');
  let now = $state(Date.now());
  let openingReport = false;
  let checking = false;
  let expiry;
  let stateRevision = 0;
  let heading = $state(), statePanel = $state(), emptyHeading = $state();
  let cancel = $state(), reopen = $state(), progress = $state(), alert = $state();
  const active = $derived(run?.status === 'running');
  const done = $derived(run?.status === 'complete');
  const validation = $derived(run?.source === 'validation');
  const destinations = $derived(validation ? validationTerminal : terminal);
  const name = $derived(active ? [validation ? t('Validating fixes') : t('Audit in progress'), t('Live')]
    : done && expired ? [destinations.complete[0], t('Report expired')]
      : destinations[run?.status] ?? [t('Audit activity'), run?.status]);
  const message = $derived(active ? (cancellation ? t('Cancelling audit…') : displayProgress(run))
    : expired ? 'The temporary report is no longer available.'
    : run?.error?.message ?? (done ? (run.auditId ? 'The report is saved in audit history.'
      : 'The temporary report is available for up to 15 minutes.')
    : 'You can reopen the setup to run another audit.'));
  const resources = $derived(resourceLines(run?.resources));
  const evidence = $derived(run?.diagnostics && JSON.stringify(run.diagnostics));
  const review = $derived(run?.reviewRequested && run.runId);
  const recent = $derived(run?.recentRules?.slice(-10).reverse() ?? []);
  const outcomes = { fail: t('Failed'), warn: t('Warning'), pass: t('Passed'), 'not-measured': t('Not measured'), advisory: t('Advisory') };
  const cancelling = $derived(cancellation || !!run?.activity?.startsWith('Cancelling'));
  const original = $derived(validation && run.baselineAuditId);
  const seconds = $derived(Math.max(0, Math.floor((now - Date.parse(run?.startedAt)) / 1000)));

  $effect(() => {
    if (!active) return;
    now = Date.now();
    const timer = setInterval(() => now = Date.now(), 1000);
    return () => clearInterval(timer);
  });

  function renderEmpty(title, explanation, action) {
    const recover = statePanel?.contains(document.activeElement);
    empty = { title, explanation, action };
    if (recover) tick().then(() => emptyHeading?.focus());
  }

  function displayRun(next) {
    const recover = statePanel?.contains(document.activeElement);
    const losingCancel = cancel && cancel === document.activeElement && next.status !== 'running';
    if (run?.runId !== next.runId || next.status !== 'running') {
      cancellation = false;
      feedback = '';
    }
    run = next;
    empty = null;
    if (recover || losingCancel) tick().then(() => (recover ? heading : reopen)?.focus());
  }
  function consume(next) {
    if (byId && next?.runId !== requestedId) {
      if (next && run?.runId === requestedId && next.runId !== requestedId && run.status === 'complete' && !run.auditId) {
        expired = true;
        displayRun(run);
      }
      return;
    }
    if (!next?.runId) {
      if (!run && !byId) renderEmpty(t('No audit running'), t('Start an audit to follow its progress here.'),
        'new');
      return;
    }
    if (run?.runId === next.runId && run.status !== 'running' && next.status === 'running') return;
    if (run?.runId !== next.runId && run?.startedAt > next.startedAt) return;
    stateRevision++;
    if (run?.runId !== next.runId || next.auditId) expired = false;
    clearTimeout(expiry);
    if (next.status === 'complete' && !next.auditId && next.finishedAt) {
      const remaining = RETENTION_MS - (Date.now() - Date.parse(next.finishedAt));
      if (Number.isFinite(remaining)) {
        if (remaining <= 0) expired = true;
        else expiry = setTimeout(() => { expired = true; displayRun(run); }, remaining);
      }
    }
    if (openOnCompletion && next.status === 'complete' && !expired) {
      if (!openingReport) {
        openingReport = true;
        const path = completedReportHref(next);
        rememberCompletedReport(next, path);
        location.replace(path);
      }
      return;
    }
    displayRun(next);
  }

  async function fetchActivity() {
    if (checking) return;
    checking = true;
    const requestedRevision = stateRevision;
    try {
      const current = byId ? await api(`/api/runs/${encodeURIComponent(requestedId)}`) : (await api('/api/runs/current')).run;
      if (requestedRevision === stateRevision) consume(current);
    } catch (error) {
      if (requestedRevision !== stateRevision) return;
      if (!run) {
        if (error.status === 404) renderEmpty(t('Audit no longer available'), t('Open the saved report in Reports or start a new audit.'));
        else renderEmpty(t('Could not load activity'), error.message,
          'retry');
      } else feedback = error.message;
    } finally { checking = false; }
  }

  async function cancelRun() {
    if (cancellation || run?.status !== 'running') return;
    const runId = run.runId;
    cancellation = true;
    progress.focus();
    try {
      const response = await api('/api/runs/current?' + new URLSearchParams({ runId }), { method: 'DELETE' });
      if (response || run?.runId !== runId || run.status !== 'running') return;
      cancellation = false;
      renderEmpty(t('This audit has ended'), t('No audit is running.'), 'reports');
      await fetchActivity();
    } catch (error) {
      if (run?.runId !== runId || run.status !== 'running') return;
      if (error.code === 'run-changed') {
        if (byId) renderEmpty(t('This audit has ended'), error.message, 'current');
        else {
          cancellation = false;
          feedback = error.message;
          await fetchActivity();
        }
        return;
      }
      cancellation = false;
      displayRun(run);
      feedback = error.message;
      await tick();
      alert?.focus();
    }
  }

  onMount(() => {
    if (requestedId && !byId) {
      renderEmpty(t('Invalid audit link'), t('Open Activity to see the current or most recent audit.'));
      return;
    }
    // Live subscribers can inspect the new resource readings as soon as announceRun returns.
    let ready = false;
    const unsubscribe = subscribeRun(next => ready ? flushSync(() => consume(next)) : consume(next));
    ready = true;
    fetchActivity();
    return () => {
      clearTimeout(expiry);
      stateRevision++;
      unsubscribe();
    };
  });
</script>

<header class="page-header">
  <div class="page-heading"><h1>{t('Activity')}</h1></div>
  <div class="page-actions"><a class="button" href="/schedules"><Icon name="schedule" />{t('Schedules')}</a></div>
</header>

{#if empty || !run}
  <div class="activity-empty" role="status" bind:this={statePanel}>
    {#if empty}
      <div class="empty-state">
        <h2 tabindex="-1" bind:this={emptyHeading}>{empty.title}</h2>
        <p>{empty.explanation}</p>
        {#if empty.action === 'new'}
          <div class="row"><a class="button primary" href="/run">{t('New audit')}</a><a class="button" href="/history">{t('View reports')}</a></div>
        {:else if empty.action === 'retry'}
          <button type="button" class="button" onclick={fetchActivity}>{t('Retry loading activity')}</button>
        {:else if empty.action === 'current'}
          <a class="button primary" href="/activity">{t('View current audit')}</a>
        {:else if empty.action === 'reports'}
          <a class="button" href="/history">{t('View reports')}</a>
        {:else}
          <a class="button primary" href="/run">{t('Start a new audit')}</a>
        {/if}
      </div>
    {:else}{t('Loading audit activity…')}{/if}
  </div>
{:else}
  <div class="activity-grid" data-run-status={run.status}>
    <section class="activity-card" aria-labelledby="activity-heading">
      <header class="row">
        <h2 id="activity-heading" tabindex="-1" bind:this={heading}>{name[0]}</h2>
        <span class="pill activity-tag">{name[1]}</span>
        {#if active && Number.isFinite(seconds)}
          <span class="activity-elapsed">{t('{time} elapsed', { time: Math.floor(seconds/60) + ':' + String(seconds % 60).padStart(2, '0') })}</span>
        {/if}
      </header>
      {#if run.url}<p class="activity-url" data-url={run.url}><SiteMark value={run.url} /><bdi>{run.url}</bdi></p>{/if}
      <RunProgress bind:this={progress} {run} text={t(message)} finalizing={active && run.activity === preparingReport} {cancelling} />
      {#if feedback}<div class="run-feedback run-error" role="alert" tabindex="-1" bind:this={alert}><p>{feedback}</p></div>{/if}
      <div class="row activity-actions">
        {#if done && !expired}
          <a class="button primary" href={completedReportHref(run)}>{t(validation ? 'Open validation report' : 'Open report')}</a>
        {/if}
        {#if active}
          <button type="button" class="button danger" disabled={cancelling} bind:this={cancel} onclick={cancelRun}>
            {t(cancelling ? 'Cancelling…' : validation ? 'Cancel validation' : 'Cancel audit')}
          </button>
        {:else}
          <a class="button" bind:this={reopen} href={original ? reportHref(original) + '#fix-queue' : setupHref(run.runId)}>
            {t(original ? 'Open original audit' : 'Reopen audit setup')}
          </a>
        {/if}
      </div>
      {#if review}{#key review}<CrawlReviewResults audit={review} />{/key}{/if}
      <details class="activity-counts" hidden={!evidence && !resources.length}>
        <summary>{t('Collection details')}</summary>
        <div class="activity-counts" hidden={!resources.length}>{#each resources as line}<p>{line}</p>{/each}</div>
        {#if evidence}<CollectionDetails evidence={JSON.parse(evidence)}/>{/if}
      </details>
    </section>
    <aside class="activity-facts" aria-labelledby="activity-facts-title">
      <h2 id="activity-facts-title">{t('Run details')}</h2>
      <dl class="run-plan">
        <div><dt>{t('Source')}</dt><dd>{t(validation ? 'Fix validation' : run.source === 'schedule' ? 'Scheduled crawl' : 'Manual audit')}</dd></div>
        <div><dt>{t('Discovered URLs')}</dt><dd>{run.crawl?.discovered ?? '—'}</dd></div>
        {#if run.crawl?.crawled != null}<div><dt>{t('Pages fetched')}</dt><dd>{run.crawl.crawled}</dd></div>{/if}
        <div><dt>{t('Pages checked')}</dt><dd>{run.pages?.completed ?? '—'}</dd></div>
        <div><dt>{t('Started')}</dt><dd>{formatDate(run.startedAt)}</dd></div>
        <div><dt>{t('Finished')}</dt><dd>{formatDate(run.finishedAt)}</dd></div>
        <div><dt>{t('Run ID')}</dt><dd><bdi>{run.runId}</bdi></dd></div>
      </dl>
    </aside>
    {#if recent.length}
      <section class="activity-checks" aria-labelledby="activity-checks-title">
        <h2 id="activity-checks-title">{t('Recent checks')}</h2>
        <div class="activity-results">
          <DataTable label={t('Recent rule results')} headers={['Check','Outcome','Observation']}>
            {#each recent as record}
              {const status = $derived(record.advisory && record.status !== 'not-measured' ? 'advisory' : record.status)}
              <tr>
                <td>{t(record.ruleName) ?? record.ruleId}</td>
                <td><span class="pill activity-check-status" data-outcome={status}>{outcomes[status] ?? status}</span></td>
                <td>{t(record.message) ?? '—'}</td>
              </tr>
            {/each}
          </DataTable>
        </div>
      </section>
    {/if}
  </div>
{/if}
