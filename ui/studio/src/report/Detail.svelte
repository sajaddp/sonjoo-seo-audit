<script>
  import { untrack } from 'svelte';
  import { t, isolateLtr, translated } from '../../../workbench/locale.js';
  import { affectedReach, api, classificationLabels, counted, issueAction, repairName, safeAddress, sharedTarget, siteArchitectureHref, urlDetailHref } from '../../../workbench/core.js';
  import HistoryDisclosure from '../library/HistoryDisclosure.svelte';
  import { defaultClass, findingHash, needsReview, pageShare, severityBreakdown, statusLabels } from './rules.js';
  import Reach from './Reach.svelte';
  import Evidence from './Evidence.svelte';
  import { structuredEvidence, briefEvidence } from './evidence.js';
  import Exposure from '../integrations/Exposure.svelte';
  import SharedDestination from '../SharedDestination.svelte';
  import Icon from '../Icon.svelte';
  import ValidationAction from '../explorer/ValidationAction.svelte';
  import IssueExports from './IssueExports.svelte';
  import EvidencePages from './EvidencePages.svelte';

  let props = $props();
  const { context, entry, fix, fixQueue, evidence, traffic } = untrack(()=>props);
  const { row, distribution, metadata, destinations, recommendation, examplePage, message, evidenceOnly, architectureFilter, explanation } = evidence.describe(context,entry,fix,fixQueue);
  const { reasons, priorityLabels, scoringRoleLabels } = evidence;
  const from = (fixQueue?'fix-':'finding-')+entry.id;
  const role = scoringRoleLabels[fix?.scoringRole ?? row.scoringRole];
  const cause = sharedTarget(fix);
  const referring = cause && fix.affectedRuleIds?.length === 1;
  const problem = ['warn','fail'].includes(entry.status);
  const pageIssue = problem && !evidenceOnly && row.targetScope !== 'site' && (fix ?? context.fixesByRule.get(entry.id))?.targetScope !== 'site' && !(fixQueue && fix?.affectedRuleIds?.length > 1);
  const share = pageIssue && pageShare(row, fixQueue ? fix : null);
  const validate = !context.result.extras?.fixValidation && (fixQueue ? fix : (problem && row.scoringRole === 'diagnostic') || context.fixesByRule.has(entry.id));
  const trafficData = $derived(traffic());
  const facts = structuredEvidence(row.details);
  let technical = $state(false);
  let busy = $state(false), feedback = $state(''), output = $state('');
  function json(details) {
    const data = JSON.stringify(details,null,2);
    return data.length>20000 ? data.slice(0,20000)+'\nFull evidence is available in the JSON export.' : data;
  }

  async function copy() {
    busy = true;
    feedback = t('Preparing English brief…');
    output = '';
    const examplePage = fix.evidencePageUrl;
    try {
      const rules = fix.affectedRuleIds ?? [fix.ruleId];
      const pageLimit = 100;
      const characterLimit = 64000;
      const shared = sharedTarget(fix);
      const siteWide = fix.targetScope === 'site';
      const title = repairName(fix);
      const distribution = severityBreakdown(row, fix, briefCount);
      const lines = [
        title !== fix.ruleName && title,
        `${fix.ruleName} (${fix.ruleId})`,
        `${distribution ?? statusLabels[fix.status] ?? fix.status} · ${affectedReach(fix, briefCount)}`
          + (Number.isFinite(fix.estimatedPoints) ? ` · ${fix.estimatedPoints} estimated points` : ''),
        fix.priorityReason && 'Priority · ' + fix.priorityReason,
        fix.whyItMatters && 'Why it matters · ' + fix.whyItMatters,
        shared && `Verified shared destination · ${shared.url} ${shared.finalUrl ? '→ ' + shared.finalUrl : '(HTTP ' + shared.statusCode + ')'}`,
        fix.hypothesis && 'Hypothesis · ' + fix.hypothesis,
        rules.length > 1 && 'Affected rules · ' + rules.join(', '),
        fix.evidence && (siteWide ? 'Site-wide evidence · ' : examplePage ? `Example from ${examplePage} · ` : 'Evidence · ') + fix.evidence,
        recommendation && (needsReview(fix) ? 'Needs verification · ' : 'Suggested fix · ') + recommendation,
        rules.length > 1 ? 'How to verify · Rerun the audit and check every affected rule against its original evidence.'
          : 'How to verify · Rerun this rule against the recorded scope and compare the findings.',
        !siteWide && 'Affected URLs and evidence',
      ].filter(Boolean);
      let characterCount = 0;
      let truncated = false;
      const seen = new Set();
      collect: for (const id of siteWide ? [] : rules) {
        for (let offset = 0; ;) {
          if (seen.size >= pageLimit) {
            truncated = true;
            break collect;
          }
          feedback = t('Preparing English brief…') + ' (' + seen.size + ')';
          const query = new URLSearchParams({ status: 'issues', limit: Math.min(50, pageLimit - seen.size), offset });
          const data = await api(`${context.base}/rules/${encodeURIComponent(id)}/pages?${query}`);
          for (const page of data.pages ?? []) {
            const key = id + '\n' + page.pageUrl;
            if (!page.pageUrl || seen.has(key)) continue;
            const url = rules.length > 1 ? id + ' · ' + page.pageUrl : page.pageUrl;
            const block = [`${url} · ${statusLabels[page.status] ?? page.status}${page.message ? ' · ' + page.message : ''}`];
            for (const value of briefEvidence(page.details)) block.push('  ' + value);
            const text = block.join('\n');
            characterCount += text.length + 1;
            if (characterCount > characterLimit || seen.size >= pageLimit) {
              truncated = true;
              break collect;
            }
            seen.add(key);
            lines.push(text);
          }
          const received = data.pages?.length ?? 0;
          offset += received;
          if (!received || offset >= data.total) break;
        }
      }
      const limitNote = truncated
        ? `Page evidence limited to ${pageLimit} rows or ${characterLimit.toLocaleString('en-US')} characters. ${briefCount(seen.size, 'row')} included. See the report for more.`
        : '';
      if (truncated) lines.push(limitNote);
      output = lines.join('\n');
      try {
        await navigator.clipboard.writeText(output);
        feedback = t('English brief copied.');
      } catch {
        feedback = t('Select the English brief below to copy it.');
      }
      if (truncated) feedback += ' ' + limitNote;
    } catch (error) {
      feedback = error.message || t('Could not prepare the English brief.');
    } finally {
      busy = false;
    }
  }
// Keep the handoff independent of both dashboard and browser language.
const briefCount = (count, label) => Number.isFinite(count)
  ? `${count.toLocaleString('en-US')} ${label}${count === 1 ? '' : 's'}` : 'Count unavailable';

</script>

{#snippet address(value,inspect=false)}
  {#if safeAddress(value)}
    <a href={safeAddress(value)} dir="ltr" rel="noopener noreferrer" target="_blank">{value}</a>
    {#if inspect && context.architectureAvailable}
      <a href={urlDetailHref(value, from, entry.id === 'links-broken-internal' ? entry.id : undefined)} class="report-inspect-url" aria-label={t('Inspect URL')+' '+isolateLtr(value)}>{t('Inspect URL')}</a>
    {/if}
  {:else}<span>{value || '—'}</span>{/if}
{/snippet}

{#snippet observation()}
  {#if translated && explanation}<p>{entry.name} — {explanation}</p>{/if}
  {#if message}<p class="report-issue-message" dir="auto">{message}</p>{/if}
  {#if row.reason}<p class="muted">{reasons[row.reason] ?? row.reason.replaceAll('-',' ')}</p>{/if}
  <Evidence data={facts}/>
  {#if row.details && Object.keys(row.details).length}
    <details class="report-disclosure" bind:open={technical}>
      <summary>{t('Technical evidence')}</summary>
      {#if technical}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Scrollable evidence is keyboard accessible.) -->
        <pre tabindex="0" aria-label={t('Technical evidence')}>{json(row.details)}</pre>
      {/if}
    </details>
  {/if}
{/snippet}

<div class="report-issue-details">
  <h3 tabindex="-1" id={from}>{entry.name}</h3>
  {#if trafficData}<details><Exposure {...trafficData}/></details>{/if}
  <div class="row report-issue-meta">
    {#if needsReview(fix)}<strong>{t('Needs verification')}</strong>
    {:else if distribution}<span>{distribution}</span>
    {:else}<span class="report-chip" data-tone={entry.status}>{t(statusLabels[entry.status]) ?? entry.status ?? '—'}</span>{/if}
    {#if entry.classification && entry.classification !== defaultClass[entry.status]}<span>{t('Classified as ')}{classificationLabels[entry.classification]}</span>{/if}
    <span class="muted">{entry.categoryName}</span><code>{entry.id}</code>
    {#if fix && !issueAction(fix) && entry.name !== t(fix.ruleName)}<span class="muted">{t(fix.ruleName)}</span>{/if}
    {#if fix && priorityLabels[fix.priority]}<span class="muted">{priorityLabels[fix.priority]}</span>{/if}
    {#if role}<span class="muted">{role}</span>{/if}
  </div>
  <div class="row issue-actions">
    {#if validate}
      <ValidationAction {context} selection={{ruleId:entry.id}} label={t(needsReview(fix)?'Recheck after changes':'Validate fix')}
        hint={t('After updating the site, review the scope and start validation to compare the new evidence with this report.')}/>
    {/if}
    {#if row.advisory || problem}<IssueExports {context} id={entry.id} type={row.advisory?'Evidence':t('Issue')}/>{/if}
    {#if fixQueue && fix}
      <div class="report-brief">
        <button class="inline-action" disabled={busy} onclick={copy}>{t('Copy for writer or AI')}</button>
        <p class="report-inline-status" role="status">{feedback}</p>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard access to scrollable brief.) -->
        <pre tabindex="0" lang="en" dir="ltr" aria-label={t('English brief')} hidden={!output}>{output}</pre>
      </div>
    {/if}
  </div>
  {#if metadata.length || pageIssue}
    <dl class="report-small-facts">{#each metadata as [label,value]}<div><dt>{label}</dt><dd>{value}</dd></div>{/each}
      {#if pageIssue}<div><dt>{t('Share of measured pages')}</dt><dd><bdi>{share || t('Unavailable')}</bdi></dd></div>{/if}
    </dl>
  {/if}
  {#if pageIssue && row.pageReach?.measured < row.pageReach?.total}
    <p class="muted">{t('This rule measured {measured} of {total} pages.', row.pageReach)}</p>
  {/if}
  {#if pageIssue && context.result.scoreReliability?.crawlScopeLimited}<p class="muted">{t('Coverage is limited to the recorded crawl.')}</p>{/if}
  {#if pageIssue && context.architectureAvailable && share}
    <Reach {context} {from} rule={entry.id}/>
  {/if}
  {#if !context.retained}<HistoryDisclosure {context} rule={entry.id}/>{/if}
  {#if destinations?.sampled}<p class="muted">{t('Only some link targets were recorded. The total number of broken destinations is unknown.')}</p>{/if}
  {#if fix?.priorityReason}<p dir="auto">{t(fix.priorityReason)}</p>{/if}
  {#if recommendation && !['pass','not-applicable'].includes(entry.status)}
    <section class="report-recommendation suggested-fix">
      <h4>{t(needsReview(fix)?'What to check':evidenceOnly?'Guidance':'Suggested fix')}</h4><p dir="auto">{t(recommendation)}</p>
    </section>
  {/if}
  {#if fix?.whyItMatters && !fix.whyItMatters.startsWith('This condition affects a technical check')}
    <section class="report-recommendation"><h4>{t('Why it matters')}</h4><p dir="auto">{t(fix.whyItMatters)}</p></section>
  {/if}
  {#if cause}
    <section class="report-example">
      <h4>{t('Verified shared destination')}</h4>
      <SharedDestination {fix}/>
      <p>{@render address(cause.url)}{#if cause.finalUrl} {t('redirects to')} {@render address(cause.finalUrl)}{:else} {t('returned HTTP')} {cause.statusCode}.{/if}</p>
      {#if referring}<EvidencePages {context} {entry} {from} {referring} {evidence}/>{/if}
    </section>
  {/if}
  {#if fix?.hypothesis}<p class="report-example">{t('Hypothesis ·')} {fix.hypothesis}</p>{/if}
  {#if fix?.affectedRuleIds?.length > 1}
    <section class="report-example"><h4>{t('Affected rules and evidence')}</h4>
      <ul>{#each fix.affectedRuleIds as id}<li><a href={findingHash(id)}>{id}</a></li>{/each}</ul>
      <ul>{#each fix.affectedUrlExamples ?? [] as url}<li>{@render address(url,true)}</li>{/each}</ul>
      <p>{t('These are sample source URLs. Check each affected rule after the repair. Estimated gains may overlap.')}</p>
    </section>
  {/if}
  {#if examplePage}
    <section class="report-example">
      <h4>{t('Evidence from one checked page')}</h4><div class="row">{@render address(examplePage,true)}</div>
      {@render observation()}
    </section>
  {:else}{@render observation()}{/if}
  <div class="row issue-links">
    <a href={findingHash(entry.id)}>{#if fixQueue && fix}{t('Review finding evidence')}<Icon name="arrow" size={14}/>{:else}{t('Link to this finding')}{/if}</a>
    {#if context.architectureAvailable && architectureFilter && problem}
      <a href={siteArchitectureHref(architectureFilter)}>{t('View in Site Architecture')}<Icon name="arrow" size={14}/></a>
    {/if}
  </div>
  {#if validate && fix?.affectedRuleIds?.length > 1}<p class="muted">{t('Validate fix checks only {rule}. Rerun the audit to verify the whole group.',{rule:entry.id})}</p>{/if}
  {#if fixQueue && Number.isFinite(fix?.estimatedPoints)}
    <details class="report-disclosure"><summary>{t('Estimated score impact')}</summary>
      <p>{t('The estimated score loss in this audit is {points}. The next score depends on the next audit’s measurements.', { points: counted(fix.estimatedPoints, 'point') })}</p>
    </details>
  {/if}
  {#if !referring}<EvidencePages {context} {entry} {from} {evidence}/>{/if}
</div>
