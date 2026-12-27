import { t } from './locale.js';
import { download } from './tools.js';
import { api, el, formatDate, table, reportHref, provisionalScore, scoreHeadlineWithheld } from './core.js';

export function recorded({ result, audit = {}, id }) {
  const run = { ...audit.run, ...result.run };
  const scope =
    result.extras?.crawlIndex?.scope?.mode ?? (run.crawl === false ? 'single' : run.crawl ? 'linked' : 'unknown');
  const rendering = run.renderingProfile
    ? 'custom'
    : run.measureCwv === true
      ? 'browser'
      : run.measureCwv === false
        ? 'HTTP'
        : 'unknown';
  const version = run.scoringVersion ?? result.scoringVersion ?? audit.scoringVersion;
  const pages = result.coverage?.measured ?? result.crawledPages ?? audit.pagesAudited;
  const partial =
    result.completionState === 'completed-with-gaps' ||
    !!result.extras?.fixValidation ||
    audit.source === 'validation' ||
    (audit.status && audit.status !== 'completed');
  const rules = new Map();
  for (const cat of result.categoryResults ?? [])
    for (const row of cat.results ?? []) {
      const single = pages === 1 && !row.notMeasured && ['fail', 'warn', 'pass'].includes(row.status);
      const measured = row.measuredPages ?? (single ? 1 : null);
      const affected =
        measured && !row.notMeasured && row.status !== 'not-measured'
          ? (row.affectedPages ?? (row.status === 'pass' ? 0 : single ? 1 : null))
          : null;
      rules.set(row.ruleId, {
        measured,
        affected,
        category: cat.categoryName || cat.categoryId,
        name: row.ruleName || row.ruleId,
        version: row.ruleVersion ?? audit.engineVersion,
        role: row.scoringRole,
      });
    }
  const score = partial || provisionalScore(result) || scoreHeadlineWithheld(result) ? null : result.overallScore;
  return {
    id: audit.auditId ?? id,
    domain: audit.domain ?? new URL(result.url).hostname,
    date: audit.completedAt ?? result.timestamp,
    start: audit.startUrl ?? result.url,
    limited: audit.scoreScopeComparable === false || result.scoreReliability?.crawlScopeLimited === true,
    method: audit.scoringMethod ?? result.scoringMethod,
    version,
    scope,
    rendering,
    pages,
    rules,
    score,
    partial,
    config: JSON.stringify([
      run.sitemapOnly,
      run.seedUrls,
      run.maxPages,
      run.maxDepth,
      run.categories,
      run.renderingProfile,
      run.mobile,
      run.mobile && run.crawl ? run.mobileBudget ?? 25 : null,
      run.simulateInteraction,
      run.enableRules,
      run.disableRules,
      run.ruleOverrides,
      run.crawlFilters,
      run.discoverSitemaps,
      run.discoverJavascript,
      run.evidenceScope,
    ]),
  };
}

export function difference(a, b, key) {
  if (a.unavailable || b.unavailable) return t('Report unavailable');
  if (a.partial || b.partial) return 'Incomplete or targeted';
  if (a.limited || b.limited) return 'Limited or incomparable scope';
  if (
    a.method !== b.method ||
    !a.version ||
    a.version !== b.version ||
    (key && (!a.rules.get(key)?.version || a.rules.get(key)?.version !== b.rules.get(key)?.version))
  )
    return 'Version differs or unknown';
  if (
    a.scope === 'unknown' ||
    a.rendering === 'unknown' ||
    a.scope !== b.scope ||
    a.rendering !== b.rendering ||
    a.config !== b.config ||
    (key && a.rules.get(key)?.role !== b.rules.get(key)?.role)
  )
    return 'Scope or measurement differs';
  if (!a.pages || a.pages !== b.pages || (key && a.rules.get(key)?.measured !== b.rules.get(key)?.measured))
    return 'Coverage differs';
  return '';
}

export function historyDifference(a, b, key) {
  if (a.unavailable || b.unavailable) return t('Report unavailable');
  if (!a.start || a.start !== b.start) return 'Different or unknown starting URL';
  return difference(a, b, key);
}

export function historyPanel(context, key) {
  const output = el('div', { class: 'stack', role: 'status' });
  const root = el(
    'details',
    {},
    el('summary', {}, key ? t('Affected page history') : t('Score and coverage history')),
    output
  );
  root.ontoggle = async () => {
    if (!root.open || output.childNodes.length) return;
    const current = recorded(context);
    output.textContent = 'Loading recent saved audits…';
    try {
      const rows = await api(
        '/api/audits?' + new URLSearchParams({ domain: current.domain, limit: 10, includeValidation: false })
      );
      const points = [];
      for (const row of rows.reverse()) {
        if (!root.open) {
          output.replaceChildren();
          return;
        }
        try {
          const report =
            row.auditId === current.id
              ? current
              : recorded(await api('/api/audits/' + encodeURIComponent(row.auditId)));
          const rule = report.rules.get(key);
          points.push({
            report,
            value: key ? rule?.affected : report.score,
            measured: key ? rule?.measured : report.pages,
          });
        } catch {
          points.push({ report: { id: row.auditId, date: row.completedAt ?? row.startedAt, unavailable: true } });
        }
      }
      const cells = points.map(({ report, value, measured }, i) => {
        const prev = points[i - 1];
        const incompatible = historyDifference(report, current, key) || (prev && historyDifference(report, prev.report, key));
        const delta = prev?.value != null && value != null && !incompatible ? +(value - prev.value).toFixed(2) : null;
        return [
          report.unavailable ? formatDate(report.date) : el(
            'a',
            { href: reportHref(report.id) + (key ? '#finding-' + encodeURIComponent(key) : '') },
            formatDate(report.date)
          ),
          value == null
            ? (report.unavailable ? t('Unavailable') : 'Unmeasured')
            : el(
                'span',
                {},
                value,
                ' ',
                el('meter', { min: 0, max: key ? Math.max(measured, value) : 100, value, 'aria-label': String(value) })
              ),
          measured ?? '—',
          incompatible || (delta == null ? '—' : (delta > 0 ? '+' : '') + delta),
        ];
      });
      output.replaceChildren(
        el(
          'small',
          {},
          'Latest 10 saved runs. Changes require matching settings, versions and measured populations. Select a date for evidence.'
        ),
        table([t('Audit'), key ? t('Affected pages') : 'Score / 100', 'Measured pages', t('Change')], cells, {
          label: t('History'),
        })
      );
    } catch (e) {
      output.textContent = e.message;
    }
  };
  return root;
}

export function compareSites(context) {
  const root = el('details', { class: 'investigation-disclosure' }, el('summary', {}, t('Compare multiple sites')));
  const box = el('div', { class: 'stack investigation-disclosure-body' });
  root.append(box);
  root.ontoggle = async () => {
    if (!root.open || box.childNodes.length) return;
    const reference = recorded(context);
    const select = el('select', { multiple: true, size: 6, 'aria-label': 'Additional audits' });
    const status = el('p', { role: 'status' });
    const output = el('div', { class: 'stack' });
    const more = el('button', {}, 'Load older audits');
    let offset = 0;
    more.onclick = async () => {
      more.disabled = true;
      try {
        const list = await api('/api/audits?status=completed&includeValidation=false&limit=50&offset=' + offset);
        for (const row of list)
          if (row.auditId !== reference.id)
            select.add(new Option(row.domain + ' · ' + formatDate(row.completedAt) + ' · ' + row.auditId, row.auditId));
        offset += list.length;
        more.hidden = list.length < 50;
      } catch (e) {
        status.textContent = e.message;
      } finally {
        more.disabled = false;
      }
    };
    const compare = el('button', {}, 'Compare selected sites');
    box.append(
      el(
        'p',
        {},
        'Reference · ' +
          reference.domain +
          '. Select up to four additional audits. Affected / evaluated counts refer to pages.'
      ),
      select,
      more,
      compare,
      status,
      output
    );
    more.click();
    select.onchange = () => {
      status.textContent = '';
      output.replaceChildren();
    };
    compare.onclick = async () => {
      const ids = [...select.selectedOptions].map((o) => o.value);
      if (!ids.length || ids.length > 4) {
        status.textContent = 'Select one to four additional audits.';
        return;
      }
      const reports = [reference];
      select.disabled = compare.disabled = true;
      status.textContent = 'Reading saved reports…';
      output.replaceChildren();
      try {
        for (const id of ids) reports.push(recorded(await api('/api/audits/' + encodeURIComponent(id))));
        const rules = new Map(reports.flatMap((r) => [...r.rules]));
        const category = el(
          'select',
          { 'aria-label': 'Comparison category' },
          new Option(t('All categories'), ''),
          [...new Set([...rules.values()].map((v) => v.category))].map((c) => new Option(c, c))
        );
        const results = el('div', { class: 'cross-site-results' });
        const save = el('button', {}, 'Export comparison');
        output.append(category, save, results);
        category.onchange = () => {
          const limits = reports.map(report => difference(reference, report));
          const columns = reports.map((r, index) =>
            [
              r.domain,
              formatDate(r.date),
              r.scope,
              r.rendering,
              (r.pages ?? t('Unknown')) + ' pages',
              'v' + (r.version ?? '?'),
              limits[index] || t('Score ') + (r.score ?? 'unavailable'),
            ].join(' · ')
          );
          const rows = [...rules]
            .filter(([, r]) => !category.value || category.value === r.category)
            .map(([id, r]) => [
              r.category + ' · ' + r.name + ' (' + id + ')',
              ...reports.map((report, index) => {
                const stat = report.rules.get(id);
                if (!stat) return 'Not recorded';
                const note = difference(reference, report, id);
                return el(
                  'a',
                  { href: reportHref(report.id) + '#finding-' + encodeURIComponent(id) },
                  (stat.affected == null ? 'Unmeasured' : stat.affected + ' / ' + stat.measured) +
                    (note && note !== limits[index] ? ' · ' + note : '')
                );
              }),
            ]);
          results.replaceChildren(
            table(['Rule · affected / evaluated pages', ...columns], rows, { label: 'Cross-site findings' })
          );
          save.onclick = () =>
            download(
              'comparison.json',
              JSON.stringify(
                {
                  columns,
                  category: category.value,
                  unit: 'affected / evaluated pages',
                  rows: rows.map((row) => row.map((cell) => cell.textContent ?? cell)),
                },
                null,
                2
              )
            );
        };
        category.onchange();
        status.textContent = 'Differences in coverage, settings or scoring versions limit comparability.';
      } catch (e) {
        status.textContent = e.message;
      } finally {
        select.disabled = compare.disabled = false;
      }
    };
  };
  return root;
}
