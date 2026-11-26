'use strict';

const indexabilityLabels = {
  indexable: 'Indexable', noindex: 'Noindex', 'robots-blocked': 'Blocked by robots.txt',
  'canonical-elsewhere': 'Canonical elsewhere', redirect: 'Redirect', 'http-status': 'HTTP status',
  'non-html': 'Non-HTML or empty', 'not-fetched': 'Not fetched',
};

function dataTable(labels, values) {
  const wrapper = node('div', undefined, 'table-scroll');
  wrapper.tabIndex = 0;
  wrapper.setAttribute('role', 'region');
  wrapper.setAttribute('aria-label', labels.join(', '));
  const table = node('table');
  const head = table.createTHead().insertRow();
  labels.forEach((label) => {
    const cell = node('th', label);
    cell.scope = 'col';
    head.append(cell);
  });
  const body = table.createTBody();
  for (const row of values) {
    const tr = body.insertRow();
    for (const value of row) {
      const cell = tr.insertCell();
      if (value instanceof HTMLElement) cell.append(value);
      else cell.textContent = value ?? '—';
    }
  }
  wrapper.append(table);
  return wrapper;
}

function crawlFacts(row) {
  const status = row.status == null ? '—' : row.finalStatus != null && row.finalStatus !== row.status
    ? `${row.status} → ${row.finalStatus}` : row.status;
  return [
    ['HTTP status', status], ['Final URL', row.finalUrl], ['Canonical', row.canonical],
    ['Indexability', indexabilityLabels[row.indexability] ?? row.indexability],
    ['Discovery source', (row.sources ?? []).join(', ') || '—'], ['Crawl depth', row.depth],
  ];
}

function comparisonList(container, title, values, format) {
  const section = node('details');
  section.append(node('summary', `${title} (${values.length})`));
  const list = node('ul');
  for (const value of values) {
    const item = node('li');
    const contents = format(value);
    item.append(contents);
    list.append(item);
  }
  section.append(list);
  container.append(section);
}

function comparisonLabel(audit) {
  const date = dateElement(audit.startedAt)?.textContent;
  return [audit.startUrl, date, audit.overallScore != null ? `${audit.overallScore}/100` : ''].filter(Boolean).join(' · ');
}

function mountComparison(panelId, selectId, resultId, base, crawl, render) {
  const panel = byId(panelId);
  const select = byId(selectId);
  const output = byId(resultId);
  panel.hidden = false;
  let primed = false;
  panel.ontoggle = async () => {
    if (!panel.open || primed) return;
    primed = true;
    select.disabled = true;
    try {
      let offset = 0;
      for (;;) {
        const reports = await api('/api/audits?limit=100&offset=' + offset);
        for (const audit of reports) {
          if (audit.auditId !== base.split('/').at(-1) && (!crawl || audit.hasCrawlInventory)) {
            select.add(new Option(comparisonLabel(audit), audit.auditId));
          }
        }
        if (reports.length < 100) break;
        offset += reports.length;
      }
      if (select.options.length === 1) output.textContent = 'Save another report to compare.';
    } catch (error) {
      output.textContent = error.message;
      primed = false;
    } finally {
      select.disabled = false;
    }
  };
  select.onchange = async () => {
    const against = select.value;
    output.replaceChildren();
    if (!against) return;
    output.textContent = 'Comparing…';
    try {
      const data = await api(`${base}/${crawl ? 'crawl' : 'compare'}?against=${encodeURIComponent(against)}`);
      if (select.value !== against) return;
      output.replaceChildren();
      render(output, data);
    } catch (error) {
      if (select.value === against) output.textContent = error.message;
    }
  };
}

function crawlComparison(output, data) {
  output.append(node('p', `Pages checked · ${data.coverage.before?.measured ?? '—'} → ${data.coverage.after?.measured ?? '—'}`));
  if (data.scopeChanged) {
    output.append(node('p', 'Crawl scope differs. Added and removed URLs can reflect coverage changes.'));
  }
  for (const setting of data.settings) {
    output.append(node('p', `${setting.option} · ${valueText(setting.previous)} → ${valueText(setting.current)}`));
  }
  comparisonList(output, 'Added URLs', data.added, pageAddress);
  comparisonList(output, 'Removed URLs', data.removed, pageAddress);
  comparisonList(output, 'Changed URLs', data.changed, ({ url, fields }) => {
    const item = node('div');
    item.append(pageAddress(url));
    for (const [key, values] of Object.entries(fields)) {
      if (key === 'inlinks') {
        const linkText = (link) => `${link.sourceUrl} · ${link.linkType} · ${link.anchor || 'No anchor text'}`;
        for (const [name, links] of [['Previous inlinks', values.before], ['Current inlinks', values.after]]) {
          comparisonList(item, name, links, linkText);
        }
      } else {
        const label = ({ status: 'HTTP status', finalStatus: 'Final HTTP status', finalUrl: 'Final URL',
          canonical: 'Canonical', indexability: 'Indexability' })[key];
        const display = (value) => key === 'indexability' ? indexabilityLabels[value] ?? valueText(value) : valueText(value);
        item.append(node('p', `${label} · ${display(values.before)} → ${display(values.after)}`));
      }
    }
    return item;
  });
}

function valueText(value) {
  if (value == null) return '—';
  return typeof value === 'object' ? JSON.stringify(value) : String(value);
}

function auditComparison(output, data) {
  const auditLink = (audit) => {
    const link = node('a', comparisonLabel(audit));
    link.href = `/audits/${encodeURIComponent(audit.auditId)}`;
    return link;
  };
  const range = node('p');
  range.append(auditLink(data.previous), ' → ', auditLink(data.current));
  output.append(range, node('p', `Score change · ${data.scoreDelta > 0 ? '+' : ''}${data.scoreDelta} points`));
  if (data.engineChanged) output.append(node('p', 'The audit engine version changed.'));
  if (data.measurementDifferences?.length) {
    const differences = node('ul');
    for (const setting of data.measurementDifferences) {
      differences.append(node('li', `${setting.option} · ${valueText(setting.previous)} → ${valueText(setting.current)}`));
    }
    output.append(node('h3', 'Measurement differences'), differences);
  }
  output.append(dataTable(['Category', 'Previous', 'Current', 'Change'], data.categoryDeltas.map((row) => [
    row.categoryName, row.previousScore, row.currentScore, row.delta,
  ])));
  for (const [key, heading] of [['improved', 'Improved rules'], ['regressed', 'Regressed rules'], ['added', 'Newly measured'], ['removed', 'No longer measured']]) {
    comparisonList(output, heading, data.rules[key], (row) => {
      const rule = node('a', `${row.ruleName} · ${statusNames.get(row.from) ?? '—'} → ${statusNames.get(row.to) ?? '—'}`);
      const audit = row.to ? data.current : data.previous;
      rule.href = `/audits/${encodeURIComponent(audit.auditId)}#finding-${encodeURIComponent(row.ruleId)}`;
      return rule;
    });
  }
}

function mountExplorer(base, crawl, retained) {
  if (!crawl?.available) return;
  const panel = byId('crawl-explorer');
  const status = byId('crawl-notice');
  const form = byId('crawl-filters');
  const filterCount = byId('crawl-filter-count');
  byId('crawl-filter-panel').open = window.matchMedia('(min-width: 621px)').matches;
  const selection = byId('crawl-url-view');
  const list = byId('crawl-list-view');
  const table = byId('crawl-table');
  const body = table.tBodies[0];
  const previous = byId('crawl-previous');
  const next = byId('crawl-next');
  const exports = byId('crawl-exports');
  const pageSize = 25;
  let query = new URLSearchParams();
  let offset = 0;
  let loaded = false;
  let loading = false;
  let listNotice = '';
  let serial = 0;
  let activeRow;

  async function inspect(url, opener) {
    if (loading) return;
    const request = ++serial;
    status.textContent = 'Opening URL…';
    try {
      const detail = await api(`${base}/crawl?${new URLSearchParams({ url })}`);
      if (serial !== request) return;
      activeRow = opener;
      byId('crawl-url-title').textContent = url;
      const facts = byId('crawl-url-facts');
      facts.replaceChildren();
      for (const [label, value] of crawlFacts(detail.row)) {
        const cell = node('dd');
        if (value && ['Final URL', 'Canonical'].includes(label)) cell.append(pageAddress(value));
        else cell.textContent = value ?? '—';
        facts.append(node('dt', label), cell);
      }
      if (detail.row.error) facts.append(node('dt', 'Fetch error'), node('dd', detail.row.error));
      const links = byId('crawl-url-links');
      links.replaceChildren();
      for (const [title, items] of [['Internal inlinks', detail.inlinks], ['Internal outlinks', detail.outlinks]]) {
        links.append(node('h4', title + ` (${items.length})`));
        if (items.length) links.append(dataTable(['Source URL', 'Target URL', 'Anchor text', 'Type'], items.map((link) => [
          pageAddress(link.sourceUrl), pageAddress(link.targetUrl), link.anchor, link.linkType,
        ])));
      }
      list.hidden = true;
      selection.hidden = false;
      status.textContent = detail.row.orphanCandidate
        ? `Orphan candidate. No inlinks found in ${crawl.coverage.measured ?? 0} of ${crawl.coverage.attempted ?? 0} pages in scope.` : '';
      byId('crawl-url-title').focus();
    } catch (error) {
      if (serial === request) status.textContent = error.message;
    }
  }

  async function load(filters = query, pageOffset = 0) {
    const request = ++serial;
    loading = true;
    table.setAttribute('aria-busy', 'true');
    status.textContent = 'Loading crawl URLs…';
    exports.hidden = true;
    try {
      const params = new URLSearchParams(filters);
      params.set('limit', pageSize);
      params.set('offset', pageOffset);
      const data = await api(`${base}/crawl?${params}`);
      if (serial !== request) return;
      if (!loaded) {
        for (const source of data.sources) byId('crawl-source').add(new Option(source, source));
        const invalid = data.invalidRows ?? [];
        byId('crawl-invalid').hidden = !invalid.length;
        byId('crawl-invalid').querySelector('ul').replaceChildren(...invalid.map((row) =>
          node('li', `Row ${row.row} · ${row.value || '(empty)'} · ${row.reason}`)));
        loaded = true;
      }
      body.replaceChildren();
      for (const row of data.rows) {
        const button = node('button', row.url, 'table-link');
        button.type = 'button';
        button.onclick = () => inspect(row.url, button);
        const tr = body.insertRow();
        tr.insertCell().append(button);
        for (const [key, value] of crawlFacts(row)) {
          const cell = tr.insertCell();
          if (value && ['Final URL', 'Canonical'].includes(key)) cell.append(pageAddress(value));
          else cell.textContent = value ?? '—';
        }
        if (row.orphanCandidate) tr.cells[4].append(node('small', 'Orphan candidate'));
      }
      query = filters;
      offset = pageOffset;
      const activeFilters = [...query.values()].filter(Boolean).length;
      filterCount.hidden = activeFilters === 0;
      filterCount.textContent = activeFilters ? `${activeFilters} applied` : '';
      const checked = data.coverage.measured ?? 0;
      const results = `${data.total} ${data.total === 1 ? 'URL' : 'URLs'}`;
      listNotice = data.total
        ? `${offset + 1}–${offset + data.rows.length} of ${results} · ${checked} ${checked === 1 ? 'page' : 'pages'} checked`
        : 'No URLs match these filters.';
      status.textContent = listNotice;
      previous.disabled = offset === 0;
      next.disabled = offset + pageSize >= data.total;
      for (const [id, kind] of [['crawl-urls-csv', 'urls'], ['crawl-broken-csv', 'broken-inlinks']]) {
        const download = new URLSearchParams(query);
        download.set('export', kind);
        byId(id).href = `${base}/crawl?${download}`;
      }
    } catch (error) {
      if (serial === request) {
        status.textContent = loaded ? `Could not update the URL list. Showing the previous results. ${listNotice}` : error.message;
      }
    } finally {
      if (serial === request) {
        loading = false;
        table.removeAttribute('aria-busy');
        exports.hidden = !loaded;
      }
    }
  }

  panel.hidden = false;
  panel.ontoggle = () => { if (panel.open && !loaded && !loading) load(); };
  form.onsubmit = (event) => {
    event.preventDefault();
    load(new URLSearchParams(new FormData(form)));
  };
  form.onreset = () => load(new URLSearchParams());
  previous.onclick = () => { if (!loading) load(query, offset - pageSize); };
  next.onclick = () => { if (!loading) load(query, offset + pageSize); };
  byId('crawl-return').onclick = () => {
    selection.hidden = true;
    list.hidden = false;
    status.textContent = listNotice;
    activeRow.focus();
  };
  if (!retained) mountComparison('crawl-comparison', 'crawl-against', 'crawl-changes', base, true, crawlComparison);
}

async function mountScoreHistory() {
  const domains = await api('/api/domains');
  if (!domains.length) return;
  const panel = byId('score-history');
  const select = byId('history-domain');
  const chart = byId('history-chart');
  const plot = byId('trend-plot');
  const status = byId('trend-status');
  const score = byId('trend-score');
  const details = byId('trend-details');
  const dateFormat = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' });
  let request = 0;
  for (const domain of domains) select.add(new Option(domain.domain, domain.domain));
  const render = async () => {
    const serial = ++request;
    const domain = select.value;
    status.textContent = 'Loading score history…';
    plot.hidden = true;
    score.hidden = true;
    details.hidden = true;
    try {
      const points = await api(`/api/domains/${encodeURIComponent(domain)}/trend?limit=100`);
      if (serial !== request) return;
      const measured = points.filter((point) => Number.isFinite(point.score));
      if (!measured.length) {
        status.textContent = 'No scores recorded for this domain yet.';
        return;
      }
      const latest = measured.at(-1).score;
      const previous = measured.at(-2)?.score;
      byId('trend-value').textContent = latest + ' / 100';
      const change = byId('trend-change');
      change.hidden = previous == null;
      const delta = latest - previous;
      change.textContent = delta === 0 ? 'No change from previous audit' :
        `${delta > 0 ? '+' : ''}${delta} ${Math.abs(delta) === 1 ? 'point' : 'points'} from previous audit`;
      score.hidden = false;

      const recent = measured.slice(-8);
      const list = byId('trend-points');
      list.replaceChildren(...recent.map((point) => {
        const item = node('li');
        const link = node('a', undefined, 'trend-point');
        link.href = `/audits/${encodeURIComponent(point.auditId)}`;
        const date = dateElement(point.date)?.textContent ?? 'Audit';
        link.setAttribute('aria-label', `${date} · ${point.score} out of 100`);
        link.title = date;
        link.style.setProperty('--trend-score', Math.max(0, Math.min(100, point.score)) + '%');
        link.append(node('span', point.score, 'trend-point-value'), node('span', undefined, 'trend-bar'));
        item.append(link);
        return item;
      }));
      const shortDate = (value) => dateElement(value) ? dateFormat.format(new Date(value)) : '';
      const first = shortDate(recent[0].date);
      const end = shortDate(recent.at(-1).date);
      byId('trend-start').textContent = first;
      byId('trend-end').textContent = end === first ? '' : end;
      plot.hidden = false;

      const rows = points.map((point) => {
        const link = node('a', dateElement(point.date)?.textContent ?? 'Open audit');
        link.href = `/audits/${encodeURIComponent(point.auditId)}`;
        return [link, point.score];
      });
      chart.replaceChildren(dataTable(['Audit', 'Score / 100'], rows));
      details.hidden = false;
      status.textContent = '';
    } catch (error) {
      if (serial === request) status.textContent = error.message;
    }
  };
  select.onchange = render;
  panel.hidden = false;
  await render();
}
