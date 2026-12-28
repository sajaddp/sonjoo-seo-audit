import { mount } from 'svelte';
import Portfolio from '../studio/src/library/Portfolio.svelte';
import Site from '../studio/src/library/Site.svelte';
import Schedules from '../studio/src/library/Schedules.svelte';
import History from '../studio/src/library/History.svelte';
import { isolateLtr, t } from './locale.js';
import { api, auditStamp, conservativeScoreBounds, counted, differentScoringModel, domainTrendPath, el, emptyState, formatDate, historyScoreNote, icon, chartPoints, pageHeader, reportHref, safeAddress, scoreChart, scoringModelLabel } from './core.js';
import { subscribeRun } from './live.js';
import { loadCrawlProfiles, profileHref, profileLabel, renderCrawlProfiles } from './profiles.js';

export const PAGE_SIZE = 25;
const OUTCOMES = {
  running: t('Running'), completed: t('Completed'), failed: t('Failed'), cancelled: t('Cancelled'),
  interrupted: t('Interrupted'), missed: t('Missed'),
};
const json = { 'Content-Type': 'application/json' };

export function pathFor(path, filters = {}) {
  const search = new URLSearchParams(Object.entries(filters).filter(([, value]) => value));
  return search.size ? `${path}?${search}` : path;
}

function localLink(href, name, className = '', attributes = {}) {
  return el('a', { href, class: className, ...attributes }, name);
}

export function websiteOrigin(value) {
  const url = safeAddress(value);
  return url ? new URL(url).origin : undefined;
}

function date(value) {
  return value && Number.isFinite(Date.parse(value))
    ? el('time', { datetime: value }, formatDate(value))
    : '—';
}

function magnitude(value) {
  return Number.isFinite(value) ? `${value > 0 ? '+' : value < 0 ? '−' : ''}${Math.abs(value)}` : '—';
}

function pill(label, tone) {
  return el('span', { class: 'pill lib-pill', 'data-tone': tone || 'neutral' }, label);
}

function score(value) {
  return Number.isFinite(value)
    ? el('span', { class: 'lib-score' }, el('strong', {}, value), el('small', {}, ' / 100'))
    : t('No score');
}

function labeled(name, control) {
  return el('label', { class: 'field lib-field' }, el('span', { class: 'label' }, name), control);
}

function options(label, values, selected) {
  const select = el('select', { 'aria-label': label });
  for (const [value, text] of values) select.add(new Option(text, value));
  select.value = values.some(([value]) => value === selected) ? selected : values[0][0];
  return select;
}

function loading(message) {
  return el('p', { class: 'lib-state muted', role: 'status' }, message);
}

function errorPanel(title, error, retry) {
  return el('div', { class: 'lib-state lib-state-error' },
    el('p', { role: 'alert' }, el('strong', {}, title), error?.message ? ` ${error.message}` : ''),
    el('button', { type: 'button', class: 'button', onClick: retry }, t('Try again')));
}

function gridTable(label, labels, rows, className = '') {
  const heads = labels.map(([title, className]) => el('th', { scope: 'col', class: className || '' }, title));
  const body = rows.map((row) => el('tr', {}, ...row.map((cell, index) => el('td', { class: labels[index][1] || '' }, cell))));
  return el('div', { class: 'table-scroll lib-table-wrap', role: 'region', 'aria-label': t('{label} scroll area', { label }), tabindex: '0' },
    el('table', { class: ('lib-table ' + className).trim(), 'aria-label': label },
      el('thead', {}, el('tr', {}, ...heads)), el('tbody', {}, ...body)));
}

export function cadence(schedule) {
  if (!schedule) return { label: t('Unscheduled'), tone: 'neutral' };
  if (!schedule.enabled) return { label: t('Paused'), tone: 'warning' };
  return { label: schedule.monitorMinutes ? schedule.monitorMinutes + ' min' : schedule.intervalHours === 24 ? t('Daily') : t('Weekly'), tone: 'positive' };
}

function scheduleState(schedule) {
  const { label, tone } = cadence(schedule);
  return pill(label, tone);
}

export function pointChange(value) {
  return t(Math.abs(value) === 1 ? '{value} point' : '{value} points', { value: isolateLtr(magnitude(value)) });
}

export function siteMenu(domain, active, origin) {
  const links = [
    [t('Overview'), 'overview', pathFor('/sites', { domain })],
    [t('Audit history'), 'reports', pathFor('/history', { domain })],
    [t('Schedules'), 'schedule', pathFor('/schedules', { domain })],
    [t('Crawl profiles'), 'settings', profileHref(origin || '')],
  ];
  const link = document.getElementById('project-link');
  link.href = links[0][2];
  link.textContent = domain;
  const nav = el('nav', { class: 'context-nav site-nav', 'aria-label': t('Site sections'), 'data-heading': t('Site') },
    links.map(([name, symbol, href]) => localLink(href, [icon(symbol, 17), name], '',
      { title: name, 'aria-current': active === name ? 'page' : null })));
  document.getElementById('section-nav').replaceChildren(nav);
}

export async function siteSchedule(host, domain) {
  try {
    const schedules = (await api('/api/schedules')).filter(item => item.domain === domain);
    if (!schedules.length) {
      host.textContent = t('No audits scheduled');
      return;
    }
    const next = schedules.filter(item => item.enabled && Number.isFinite(Date.parse(item.nextAt)))
      .sort((a, b) => Date.parse(a.nextAt) - Date.parse(b.nextAt))[0];
    const active = schedules.filter(item => item.enabled).length;
    const first = next ?? schedules.find(item => item.enabled) ?? schedules[0];
    host.replaceChildren(el('strong', {}, next ? 'Next audit ' : active ? 'Next audit time unavailable' : 'Audits paused'),
      next && date(next.nextAt), ' · ', first.monitorMinutes ? first.monitorMinutes + ' min' : first.intervalHours === 24 ? t('Daily') : t('Weekly'),
      schedules.length > 1 ? ` · ${active} active · ${schedules.length - active} paused` : active ? ' · Active' : '');
  } catch {
    host.textContent = 'Could not load the audit schedule.';
  }
}

export function renderSites(main, { url }) {
  if (url.hash === '#crawl-profiles' || url.searchParams.has('profileSite')) {
    main.append(pageHeader({ title: t('Sites'), actions: localLink('/sites', t('All sites'), 'button') }),
      renderCrawlProfiles(url.searchParams.get('profileSite') || '', site => {
        const { hostname, origin } = new URL(site);
        siteMenu(hostname, t('Crawl profiles'), origin);
      }));
    return;
  }
  const domain = url.searchParams.get('domain');
  if (domain) {
    main.classList.add('studio-overview');
    return mount(Site, { target: main, props: { domain } });
  }
  main.classList.add('studio-library');
  mount(Portfolio, { target: main });
}

export async function loadTrend(domain, trend) {
  trend.setAttribute('aria-busy', 'true');
  trend.replaceChildren(loading(t('Loading score history…')));
  try {
    const recorded = await api(domainTrendPath(domain, 100));
    if (!recorded.length) {
      trend.replaceChildren(el('p', { class: 'lib-state muted' }, t('No completed audits with a recorded score.')));
      return;
    }
    const latest = recorded.at(-1);
    const previous = recorded.at(-2);
    const points = chartPoints(recorded);
    const modelChanged = previous && differentScoringModel(previous, latest);
    let difference;
    if (previous && !modelChanged && chartPoints([previous, latest]).length === 2) {
      const comparison = await api(`/api${reportHref(latest.auditId)}/compare?` + new URLSearchParams({ against: previous.auditId }))
        .catch(() => null);
      difference = comparison?.scoreDelta;
    }
    const detail = previous || !trend.closest('.studio-overview') ? el('div', { class: 'lib-trend-details' },
      el('div', {}, el('span', { class: 'lib-meta' }, t('Latest audit')), historyScoreNote(latest, true) ?? score(latest.score),
        el('span', { class: 'lib-meta' }, scoringModelLabel(latest.scoringVersion))),
      Number.isFinite(difference) && el('div', {}, el('span', { class: 'lib-meta' }, t('Difference from previous audit')),
        el('strong', {}, pointChange(difference))),
      modelChanged && el('p', { class: 'muted' }, t('Scoring model changed since the previous audit.')),
      previous ? localLink(`${reportHref(latest.auditId)}#audit-comparison`, t('Compare last two audits'), 'button lib-small-button') :
        localLink(reportHref(latest.auditId), t('Open latest report'), 'button lib-small-button')) : '';
    const records = recorded.filter((point) => Number.isFinite(point.score) || conservativeScoreBounds(point)).reverse().map((point) => [
      localLink(reportHref(point.auditId), auditStamp(point.auditId, point.date), 'lib-strong-link'), historyScoreNote(point, true) ?? score(point.score),
      scoringModelLabel(point.scoringVersion),
      point.engineVersion || '—',
    ]);
    trend.replaceChildren(detail, points.length ? scoreChart(points)
      : el('p', { class: 'lib-state muted' }, t('No comparable scores available to plot.')));
    if (records.length) {
      trend.append(el('details', { class: 'lib-history-detail' }, el('summary', {},
        t(records.length === 1 ? 'View {count} recorded score' : 'View {count} recorded scores', { count: records.length })),
        gridTable(t('Recorded scores'), [[t('Date and time')], [t('Score')], [t('Scoring model')], [t('Engine version')]], records)));
    }
  } catch (error) {
    trend.replaceChildren(errorPanel(t('Could not load score history.'), error, () => loadTrend(domain, trend)));
  } finally {
    trend.setAttribute('aria-busy', 'false');
  }
}

export function renderLibrary(main) {
  main.classList.add('studio-library');
  mount(History, { target: main });
}

function scheduleOutcome(run) {
  const outcome = run.status === 'missed' && run.missedCount ? counted(run.missedCount, 'missed run') : OUTCOMES[run.status] || run.status;
  const tone = ({ completed: 'positive', running: 'positive', failed: 'negative', missed: 'warning', interrupted: 'warning' })[run.status];
  return [date(run.dueAt), pill(outcome, tone),
    el('div', { class: 'lib-run-evidence' },
      run.alert && el('details', {},
        el('summary', {}, 'Regression alert · ', counted(run.alert.affectedPages, 'affected URL')),
        localLink(reportHref(run.baselineId), 'Baseline report'),
        el('p', {}, 'Up to 20 verified changes, failures first.'),
        ...run.alert.examples.map(item => el('p', {}, item.rule, ' · ', item.before, ' → ', item.after, ' · ',
          localLink(reportHref(run.auditId) + '#crawl-url=' + encodeURIComponent(item.url), item.url)))),
      run.monitorResult || '',
      !run.monitorResult && run.status === 'completed' && (!run.baselineId || !run.auditId) && el('span', {}, 'Comparable evidence unavailable'),
      run.error ? el('p', { class: 'muted' }, run.error) : null,
      run.baselineId && Number.isFinite(run.scoreDelta) ? el('span', {}, `${magnitude(run.scoreDelta)} points`) : null,
      Number.isFinite(run.regressedRules) ? el('span', {}, counted(run.regressedRules, 'regressed rule')) : null),
    run.auditId ? localLink(reportHref(run.auditId), t('Open report'), 'lib-strong-link') : '—'];
}

const linkedProfile = ({ options }) => options?.crawl === true && !options.urlList;
const unavailableDefault = (profiles) => profiles.some((profile) => profile.isDefault && !linkedProfile(profile));
const scheduleProfileHint = 'With no site default, the schedule uses saved audit settings. If a followed default changes to a non-linked scope, the scheduled run is recorded as failed.';

function scheduleProfileValues(profiles = []) {
  return [['default', 'Follow site default'], ['frozen', 'Keep saved audit settings'],
    ...profiles.filter(linkedProfile)
      .map((profile) => [String(profile.id), profileLabel(profile)])];
}

function binding(value) {
  return value === 'default' || value === 'frozen'
    ? { profileMode: value } : { profileMode: 'named', profileId: Number(value) };
}

function applyScheduleProfiles(select, profiles, selected = select.value) {
  const values = scheduleProfileValues(profiles);
  if (selected && !values.some(([value]) => value === selected)) values.push([selected, 'Unavailable saved profile']);
  select.replaceChildren(...values.map(([value, name]) => new Option(name, value)));
  select.querySelector('option[value="default"]').disabled = unavailableDefault(profiles);
  select.value = selected || 'default';
}

function monitorTiming(initial = 30, enabled = true) {
  const minutes = el('input', { type: 'number', min: 15, max: 720, value: initial, required: true });
  const preview = el('p', { class: 'muted', role: 'status' });
  const panel = el('div', { class: 'stack' }, labeled(t('Interval in minutes (15–720)'), minutes), preview);
  minutes.oninput = () => {
    const n = minutes.valueAsNumber;
    preview.textContent = minutes.validity.valid ? [
      t('Check noindex and title on the public start URL only. Up to {count} requests per day including robots.txt.', { count: 2 * Math.ceil(1440 / n) }),
      enabled ? t('Next check around {time}', { time: formatDate(new Date(Date.now() + n * 60000).toISOString()) })
        : t('First check {count} minutes after resuming', { count: n }),
      t('Keep Sonjoo running. No profile, sign-in or external delivery.'),
    ].join(' ') : '';
  };
  minutes.oninput();
  return { minutes, panel };
}

function scheduleForm(available, initialDomain, scheduledOrigins, created) {
  const domain = options(t('Domain to schedule'), [['', t('Choose a domain')], ...available.map((item) => [item.domain, item.domain])], initialDomain);
  const report = options(t('Saved audit'), [['', t('Choose a report')]], '');
  const interval = options(t('Frequency'), [['24', t('Daily')], ['168', t('Weekly')], ['monitor', t('Page monitor')]], '24');
  const profile = options(t('Schedule crawl profile'), scheduleProfileValues(), 'default');
  const profileStatus = el('p', { class: 'lib-form-notice muted', role: 'status' });
  const notice = el('p', { role: 'status', class: 'lib-form-notice muted' });
  const error = el('p', { role: 'alert', class: 'lib-form-notice lib-error-copy', hidden: true });
  const more = el('button', { type: 'button', class: 'button lib-small-button', hidden: true }, t('Load older reports'));
  const submit = el('button', { type: 'submit', class: 'button primary', disabled: true }, t('Create schedule'));
  const { minutes, panel } = monitorTiming();
  const monitorUrl = el('bdi', { dir: 'ltr' });
  panel.prepend(monitorUrl);
  const form = el('form', { class: 'lib-new-schedule-form' },
    el('div', { class: 'lib-schedule-form-fields' }, labeled(t('Domain to schedule'), domain), labeled(t('Saved audit'), report), labeled(t('Frequency'), interval)),
    el('div', { class: 'schedule-profile-field' }, labeled(t('Crawl profile for scheduled runs'), profile), profileStatus),
    panel, notice, error, el('div', { class: 'row lib-form-actions' }, submit, more));
  interval.onchange = () => {
    panel.hidden = minutes.disabled = interval.value !== 'monitor';
    profile.closest('.schedule-profile-field').hidden = !panel.hidden;
    minutes.oninput();
  };
  interval.onchange();
  let serial = 0;
  let offset = 0;
  let loading = false;
  let saving = false;
  let profileLoad = 0;
  let loadingProfiles = false;
  const known = new Map();
  function update() {
    monitorUrl.textContent = known.get(report.value) || '';
    submit.disabled = saving || loading || loadingProfiles || !report.value;
  }
  async function loadProfiles() {
    const request = ++profileLoad;
    const selected = known.get(report.value);
    applyScheduleProfiles(profile, [], 'default');
    profile.disabled = loadingProfiles = Boolean(selected);
    profileStatus.textContent = selected ? 'Loading linked crawl profiles…' : '';
    update();
    if (!selected) return;
    try {
      const profiles = await loadCrawlProfiles(selected);
      if (request !== profileLoad) return;
      applyScheduleProfiles(profile, profiles, unavailableDefault(profiles) ? 'frozen' : 'default');
      profileStatus.textContent = unavailableDefault(profiles)
        ? 'The current site default has a non-linked scope. Use saved audit settings or choose a linked crawl profile.'
        : scheduleProfileHint;
    } catch (failure) {
      if (request !== profileLoad) return;
      profileStatus.textContent = `Named profiles could not be loaded. ${failure.message}`;
      profile.value = 'frozen';
      profileStatus.append(' ', el('button', { type: 'button', class: 'button lib-small-button', onclick: loadProfiles }, 'Retry profiles'));
    } finally {
      if (request === profileLoad) {
        profile.disabled = loadingProfiles = false;
        update();
      }
    }
  }
  async function loadReports(append = false) {
    const request = ++serial;
    loading = Boolean(domain.value);
    error.hidden = true;
    if (!append) {
      report.replaceChildren(new Option(t('Choose a report'), ''));
      report.disabled = true;
      more.hidden = true;
      offset = 0;
      known.clear();
      loadProfiles();
    }
    update();
    if (!domain.value) {
      notice.textContent = '';
      return;
    }
    notice.textContent = 'Loading saved audits…';
    more.setAttribute('aria-disabled', 'true');
    try {
      const rows = await api(pathFor('/api/audits', { domain: domain.value, status: 'completed', includeValidation: 'false',
        limit: PAGE_SIZE, offset: String(offset) }));
      if (serial !== request) return;
      for (const row of rows) {
        if (known.has(row.auditId) || scheduledOrigins.has(websiteOrigin(row.startUrl))) continue;
        report.add(new Option(`${formatDate(row.startedAt)} · #${row.auditId.split('-').at(-1)} · ${row.startUrl}`, row.auditId));
        known.set(row.auditId, row.startUrl);
      }
      offset += rows.length;
      report.disabled = !known.size;
      more.hidden = rows.length < PAGE_SIZE;
      more.textContent = t('Load older reports');
      notice.textContent = known.size ? '' : 'No completed reports from an unscheduled website origin are shown.';
    } catch (failure) {
      if (serial !== request) return;
      notice.textContent = '';
      error.textContent = `Could not load reports. ${failure.message}`;
      error.hidden = false;
      more.hidden = false;
      more.textContent = 'Retry loading reports';
    } finally {
      if (serial === request) {
        loading = false;
        more.removeAttribute('aria-disabled');
        update();
      }
    }
  }
  domain.onchange = () => loadReports();
  report.onchange = () => { error.hidden = true; loadProfiles(); update(); };
  more.onclick = () => { if (!loading) loadReports(true); };
  form.onsubmit = async (event) => {
    event.preventDefault();
    if (saving || loading || loadingProfiles || !report.value) return;
    const selected = domain.value;
    const cadence = interval.value === 'monitor'
      ? { intervalHours: 24, monitorMinutes: minutes.valueAsNumber, profileMode: 'frozen' }
      : { intervalHours: Number(interval.value), ...binding(profile.value) };
    saving = minutes.disabled = true;
    error.hidden = true;
    submit.textContent = 'Creating schedule…';
    update();
    for (const control of [domain, report, interval, profile]) control.disabled = true;
    try {
      const detail = await api(`/api/audits/${encodeURIComponent(report.value)}`);
      if (detail.result?.extras?.crawlIndex?.scope?.mode === 'list') {
        throw new Error('Choose a saved website audit. URL-list audits can’t start a recurring website crawl.');
      }
      await api('/api/schedules', { method: 'POST', headers: json,
        body: JSON.stringify({ auditId: report.value, ...cadence }) });
      await created(selected);
    } catch (failure) {
      error.textContent = failure.message;
      error.hidden = false;
      if (document.activeElement === document.body) report.focus();
    } finally {
      saving = false;
      interval.onchange();
      submit.textContent = t('Create schedule');
      for (const control of [domain, report, interval, profile]) control.disabled = false;
      update();
    }
  };
  loadReports();
  return form;
}

export function renderScheduleManager(host, { domain, state }) {
  const summary = el('p', { class: 'muted lib-monitor-summary', role: 'status' });
  const status = el('p', { class: 'lib-form-notice muted', role: 'status' });
  const issue = el('div');
  const list = el('div', { class: 'lib-schedule-list', 'aria-busy': 'true' }, loading('Loading scheduled crawls…'));
  const createBody = el('div');
  const create = el('details', { class: 'lib-new-schedule', id: 'new-schedule' }, el('summary', {}, icon('plus', 16), t('Create a schedule')), createBody);
  host.append(create, summary, status, issue, list);
  let snapshot = '';
  let rows = [];
  let pending = false;
  let serial = 0;
  let runState;
  let activeScheduleRun;
  const changing = new Set();

  function scheduleCard(schedule) {
    const { id, domain, enabled, intervalHours, nextAt, runs = [] } = schedule;
    const score = el('input', { type: 'number', min: 0, max: 100, required: true, value: schedule.alerts?.scoreDrop ?? 0 });
    const pages = el('input', { type: 'number', min: 0, max: 4294967295, required: true, value: schedule.alerts?.affectedPages ?? 0 });
    const alerts = el('details', { class: 'lib-run-history', 'data-schedule': 'alerts-' + id },
      el('summary', { 'data-schedule-control': id + '-alerts' }, 'Local regression alerts · ', schedule.alerts ? t('On') : t('Off')),
      el('form', { class: 'schedule-profile-editor', onsubmit: event => {
        event.preventDefault();
        mutate(schedule, { alerts: { scoreDrop: score.valueAsNumber, affectedPages: pages.valueAsNumber } }, 'alerts');
      } }, el('p', { class: 'muted' }, 'Alert when either minimum is reached. Zero disables that threshold. Results stay on this device.'),
        el('div', { class: 'row' }, labeled('Score drop', score), labeled('Affected URLs', pages),
          el('button', { type: 'submit', class: 'button lib-small-button' }, 'Save alert thresholds'))));
    const monitor = schedule.monitorMinutes;
    const frequency = monitor ? monitor + ' min' : intervalHours === 24 ? 'daily' : 'weekly';
    const timing = monitorTiming(monitor || 30, enabled);
    const observation = runs.find(run => run.monitorResult)?.monitorResult;
    const monitorForm = el('details', { class: 'lib-run-history', 'data-schedule': 'monitor-' + id },
      el('summary', {}, monitor ? 'Change interval' : 'Monitor one page instead'),
      el('form', { class: 'stack', onsubmit: event => {
        event.preventDefault();
        mutate(schedule, { monitorMinutes: timing.minutes.valueAsNumber }, 'frequency');
      } }, el('bdi', {}, schedule.sourceUrl), timing.panel,
      el('button', { type: 'submit', class: 'button lib-small-button' }, monitor ? 'Save interval' : 'Switch to page monitor')));
    monitorForm.ontoggle = timing.minutes.oninput;
    const following = frequency === 'daily' ? 'weekly' : 'daily';
    const mutation = (label, key, change) => el('button', { class: 'button lib-small-button', type: 'button',
      'aria-label': `${label} for ${domain}`, 'data-schedule-control': `${id}-${key}`, 'aria-disabled': changing.has(id) ? 'true' : null,
      onClick: () => mutate(schedule, change, key) }, label);
    const open = el('details', { class: 'lib-run-history', 'data-schedule': id },
      el('summary', {}, `Recent runs (${runs.length})`),
      runs.length ? gridTable(`Recent runs for ${domain}`, [['Due'], ['Outcome'], ['Change from baseline'], [t('Saved report')]], runs.map(scheduleOutcome)) :
        el('p', { class: 'lib-state muted' }, 'This crawl has no run history yet.'));
    const tracked = runState?.status === 'running' && runState.source === 'schedule' && runState.url === schedule.url;
    const savedMode = schedule.profileMode ?? 'frozen';
    const profileText = savedMode === 'frozen' ? 'Saved audit settings' : savedMode === 'named'
      ? schedule.profileAvailable === false ? 'Saved profile unavailable' : schedule.profileName || 'Saved crawl profile'
      : schedule.profileAvailable === false ? 'Site default unavailable'
        : schedule.profileName ? `Site default · ${schedule.profileName}` : 'Site default · saved audit fallback';
    const currentBinding = savedMode === 'named' ? String(schedule.profileId) : savedMode;
    const editorLabel = el('summary', { 'data-schedule-control': `${id}-profile` }, 'Change crawl profile');
    const editor = el('details', { class: 'lib-run-history schedule-profile-controls', 'data-schedule': `profile-${id}` }, editorLabel);
    const select = options(t('Schedule crawl profile'), scheduleProfileValues(), 'default');
    applyScheduleProfiles(select, [], currentBinding);
    const saveProfile = el('button', { type: 'submit', class: 'button lib-small-button', disabled: true }, 'Save schedule profile');
    const profileMessage = el('p', { class: 'muted lib-meta', role: 'status' });
    const profileForm = el('form', { class: 'schedule-profile-editor' },
      el('div', { class: 'row' }, labeled(t('Crawl profile'), select), saveProfile), profileMessage);
    editor.append(profileForm);
    let profileLoaded = false;
    let profileLoading = false;
    async function fillProfiles() {
      if (profileLoaded || profileLoading || !editor.open) return;
      profileLoading = true;
      select.disabled = true;
      profileMessage.textContent = 'Loading linked crawl profiles…';
      try {
        const profiles = await loadCrawlProfiles(schedule.sourceUrl || schedule.url);
        applyScheduleProfiles(select, profiles, currentBinding);
        profileLoaded = true;
        profileMessage.textContent = unavailableDefault(profiles)
          ? 'The current site default has a non-linked scope. Use saved audit settings or choose a linked crawl profile.'
          : scheduleProfileHint;
      } catch (error) {
        profileMessage.textContent = error.message;
        profileMessage.append(' ', el('button', { type: 'button', class: 'button lib-small-button', onclick: fillProfiles }, 'Retry profiles'));
      } finally {
        profileLoading = false;
        select.disabled = false;
      }
    }
    editor.ontoggle = fillProfiles;
    select.onchange = () => { saveProfile.disabled = currentBinding === select.value; };
    profileForm.onsubmit = (event) => {
      event.preventDefault();
      if (!saveProfile.disabled && !profileLoading) {
        saveProfile.disabled = true;
        mutate(schedule, binding(select.value), 'profile');
      }
    };
    return el('article', { class: 'lib-schedule-row', 'aria-label': `Schedule for ${domain}` },
      el('div', { class: 'lib-schedule-top' }, el('div', { class: 'lib-identity' },
        el('span', { class: 'lib-site-icon', 'aria-hidden': 'true' }, icon('clock', 17)), el('div', {},
          el('h3', {}, localLink(pathFor('/sites', { domain }), domain, 'lib-strong-link')),
          el('p', { class: 'lib-meta' }, schedule.url),
          el('p', { class: 'lib-meta' }, monitor ? ['Last successful check · ', date(schedule.lastCheck),
            ' · ', observation || (schedule.lastCheck ? 'Outside recent runs' : 'Awaiting first check'),
            runs[0] && !runs[0].monitorResult && ' · Check recent runs for gaps'] : profileText))),
      el('div', { class: 'lib-schedule-facts' }, tracked ? localLink(pathFor('/activity', { run: runState.runId }), pill(t('Running'), 'positive')) : scheduleState(schedule),
        el('span', { class: 'lib-meta' }, enabled && nextAt ? 'Next run ' : 'Cadence ', enabled && nextAt ? date(nextAt) : frequency))),
      monitor && /(?:New|Recovered) ·/.test(observation) && el('strong', {}, 'Page changed. Review recent runs.'),
      !monitor && runs[0]?.alert && el('strong', {}, 'Regression alert in the latest run. Review recent runs.'),
      !monitor && editor, !monitor && alerts, monitorForm, open,
      el('div', { class: 'lib-schedule-actions' }, mutation(monitor ? 'Switch to daily crawl' : `Switch to ${following}`, 'frequency', { intervalHours: following === 'daily' ? 24 : 168 }),
        mutation(enabled ? t('Pause schedule') : t('Resume schedule'), 'enabled', { enabled: !enabled })));
  }

  function show(focusKey) {
    const opened = new Set([...list.querySelectorAll('details[open]')].map((detail) => detail.dataset.schedule));
    const scoped = domain ? rows.filter((item) => item.domain === domain) : rows;
    const visible = scoped.filter((item) => state === 'active' ? item.enabled : state === 'paused' ? !item.enabled : true);
    const active = scoped.filter(item => item.enabled).length;
    summary.textContent = t('{active} active · {paused} paused', { active, paused: scoped.length - active });
    if (!visible.length) {
      const action = scoped.length ? localLink(pathFor('/schedules', { domain }), t('Show all schedules'), 'button') : null;
      list.replaceChildren(emptyState(scoped.length ? t(state === 'paused' ? 'No paused schedules' : 'No active schedules') : t('No scheduled crawls'),
        scoped.length ? t('Choose another monitoring status to see more schedules.') : t('Set up a recurring crawl from a saved website audit.'), action));
    } else list.replaceChildren(...visible.map(scheduleCard));
    for (const detail of list.querySelectorAll('details')) detail.open = opened.has(detail.dataset.schedule);
    if (focusKey) {
      const control = [...list.querySelectorAll('[data-schedule-control]')].find((item) => item.dataset.scheduleControl === focusKey);
      (control || host.closest('section')?.querySelector('h2'))?.focus({ preventScroll: true });
    }
  }

  async function load({ quiet = false, focusKey } = {}) {
    if (pending && quiet) return false;
    const request = ++serial;
    pending = true;
    if (!quiet) list.setAttribute('aria-busy', 'true');
    try {
      const schedules = await api('/api/schedules');
      if (request !== serial) return true;
      const value = JSON.stringify(schedules);
      if (value !== snapshot || focusKey) {
        rows = schedules;
        snapshot = value;
        const focused = document.activeElement;
        show(focused === document.body ? focusKey : focused?.dataset?.scheduleControl);
      }
      issue.replaceChildren();
      return true;
    } catch (error) {
      if (request !== serial) return true;
      if (!quiet || !snapshot) issue.replaceChildren(errorPanel(t('Could not load schedules.'), error, () => load()));
      if (!snapshot) list.replaceChildren();
      return false;
    } finally {
      if (request === serial) {
        pending = false;
        list.setAttribute('aria-busy', 'false');
      }
    }
  }

  async function mutate(schedule, change, control) {
    if (changing.has(schedule.id)) return;
    const focusKey = `${schedule.id}-${control}`;
    changing.add(schedule.id);
    for (const related of list.querySelectorAll('[data-schedule-control]')) {
      if (related.dataset.scheduleControl.startsWith(`${schedule.id}-`)) related.setAttribute('aria-disabled', 'true');
    }
    issue.replaceChildren();
    status.textContent = `Updating the schedule for ${schedule.domain}…`;
    try {
      await api(`/api/schedules/${encodeURIComponent(schedule.id)}`, { method: 'PATCH', headers: json, body: JSON.stringify(change) });
      changing.delete(schedule.id);
      if (await load({ focusKey })) status.textContent = `Schedule for ${schedule.domain} updated.`;
      else status.textContent = 'The schedule was updated. Refresh to see the latest settings.';
    } catch (error) {
      status.textContent = '';
      issue.replaceChildren(errorPanel('Could not update the schedule.', error, () => mutate(schedule, change, control)));
    } finally {
      changing.delete(schedule.id);
      for (const related of list.querySelectorAll('[data-schedule-control]')) {
        if (related.dataset.scheduleControl.startsWith(`${schedule.id}-`)) related.removeAttribute('aria-disabled');
      }
    }
  }

  async function prepareForm() {
    if (!create.open || createBody.querySelector('form')) return;
    createBody.replaceChildren(loading('Loading saved domains…'));
    try {
      const [domains, schedules] = await Promise.all([api('/api/domains'), api('/api/schedules')]);
      if (!domains.length) {
        createBody.replaceChildren(el('div', { class: 'lib-new-schedule-form' },
          el('div', { class: 'row' }, el('span', {}, 'Save a website audit before scheduling a crawl.'),
            localLink('/run?crawl=true', 'Set up a website audit'))));
        return;
      }
      const scheduledOrigins = new Set(schedules.map((schedule) => schedule.origin || websiteOrigin(schedule.url)));
      createBody.replaceChildren(scheduleForm(domains, domain, scheduledOrigins, async (selected) => {
        create.open = false;
        createBody.replaceChildren();
        await load();
        status.textContent = `Schedule created for ${selected}.`;
        create.querySelector('summary').focus({ preventScroll: true });
      }));
    } catch (error) {
      createBody.replaceChildren(errorPanel('Could not load available domains.', error, prepareForm));
    }
  }
  create.addEventListener('toggle', () => {
    if (!create.open && location.hash === '#new-schedule') history.replaceState(null, '', location.pathname + location.search);
    prepareForm();
  });
  if (location.hash === '#new-schedule') create.open = true;
  subscribeRun((state) => {
    const now = state?.source === 'schedule' && state.status === 'running' ? state : null;
    const current = now?.runId;
    if (activeScheduleRun !== current) {
      runState = now;
      activeScheduleRun = current;
      if (snapshot) show(document.activeElement?.dataset?.scheduleControl);
      load({ quiet: true });
    }
  });
  window.setInterval(() => { if (!document.hidden && !changing.size) load({ quiet: true }); }, 15000);
  return load();
}

export function renderSchedules(main) {
  main.classList.add('studio-library');
  mount(Schedules, { target: main });
}
