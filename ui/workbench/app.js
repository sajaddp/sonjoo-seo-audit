import '../studio/src/studio.css';
import { mount, flushSync } from 'svelte';
import Rail from '../studio/src/Rail.svelte';
import { translated, t } from './locale.js';
import { api, el, getInfo, icon, pageHeader, siteMark } from './core.js';
import { subscribeRun } from './live.js';

const select = (query) => document.querySelector(query);
const main = select('#route-content');
const controller = new URL(location.href);

function initializeShell() {
  // Translate the fixed shell before any report or user-supplied content is inserted.
  if (translated) {
    const shell = '.skip-link, .sidebar, .topline *, #project-picker *, .workbench-footer a';
    const donation = '.page-heading h1, .page-heading .page-description, .support-intro p, .support-intro strong, '
      + '.wallet .muted, .wallet summary, .wallet details p:first-of-type';
    for (const element of document.querySelectorAll(shell + ', ' + donation)) {
      for (const attr of ['aria-label', 'title', 'placeholder']) {
        if (element.hasAttribute(attr)) element.setAttribute(attr, t(element.getAttribute(attr)));
      }
      for (const child of element.childNodes) {
        if (child.nodeType === Node.TEXT_NODE) child.data = t(child.data);
      }
    }
  }
  for (const element of document.querySelectorAll('[data-icon]')) element.append(icon(element.dataset.icon, 18));

  mount(Rail, { target: select('#sidebar') });
  flushSync();
  select('.skip-link').addEventListener('click', (event) => {
    event.preventDefault();
    main.focus({ preventScroll: true });
    main.scrollIntoView({ block: 'start' });
  });

  const menu = select('.menu-button');
  const closeMenu = select('.sidebar-close');
  const shade = select('.nav-shade');
  const sidebar = select('#sidebar');
  const content = select('.workarea');
  const phone = matchMedia('(max-width: 920px)');
  const collapse = select('.rail-toggle');
  for (const item of sidebar.querySelectorAll('a, summary')) {
    item.title = item.getAttribute('aria-label') || item.textContent.trim();
  }
  const hint = el('span', { class: 'nav-hint', 'aria-hidden': 'true', hidden: true });
  document.body.append(hint);
  function showHint(event) {
    const action = event.target.closest('a, summary, button');
    if (!action || phone.matches || !document.documentElement.classList.contains('compact')) return;
    hint.textContent = action.title || action.getAttribute('aria-label') || action.textContent.trim();
    const box = action.getBoundingClientRect();
    hint.style.top = Math.min(innerHeight - 36, Math.max(4, box.top)) + 'px';
    hint.hidden = false;
  }
  const hideHint = () => { hint.hidden = true; };
  sidebar.addEventListener('focusin', showHint);
  sidebar.addEventListener('focusout', hideHint);
  sidebar.addEventListener('pointerover', showHint);
  sidebar.addEventListener('pointerout', hideHint);
  sidebar.addEventListener('scroll', hideHint);
  sidebar.addEventListener('click', hideHint);
  document.addEventListener('keydown', event => { if (event.key === 'Escape') hideHint(); });
  function setCompact(compact) {
    hideHint();
    document.documentElement.classList.toggle('compact', compact);
    collapse.setAttribute('aria-expanded', String(!compact));
    collapse.setAttribute('aria-label', compact ? t('Expand navigation') : t('Collapse navigation'));
  }
  setCompact(document.documentElement.classList.contains('compact'));
  window.addEventListener('storage', (event) => {
    if (event.key === 'sonjoo-compact.v1' || event.key === null) setCompact(event.newValue === 'true');
  });
  collapse.onclick = () => {
    const compact = !document.documentElement.classList.contains('compact');
    setCompact(compact);
    try { localStorage.setItem('sonjoo-compact.v1', String(compact)); } catch { /* Per-page preference. */ }
  };
  const setMenu = (open, restore = true) => {
    if (open && !phone.matches) return;
    document.body.classList.toggle('nav-open', open);
    menu.setAttribute('aria-expanded', String(open));
    shade.hidden = !open;
    content.inert = open;
    select('.skip-link').inert = open;
    if (open) closeMenu.focus();
    else if (restore && phone.matches) menu.focus();
  };
  menu.hidden = false;

  menu.addEventListener('click', () => setMenu(true));
  closeMenu.addEventListener('click', () => setMenu(false));
  shade.addEventListener('click', () => setMenu(false));
  sidebar.addEventListener('keydown', (event) => {
    if (!document.body.classList.contains('nav-open') || event.target.closest('dialog:modal')) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      setMenu(false);
    }
    if (event.key === 'Tab') {
      const links = [...sidebar.querySelectorAll('a, button, summary')].filter(node => node.getClientRects().length);
      const first = links[0];
      const last = links.at(-1);
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    }
  });
  window.addEventListener('keydown', event => {
    if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 'k' || select('dialog:modal')) return;
    event.preventDefault();
    if (phone.matches) setMenu(false, false);
    (select('[data-page-search]') ?? select('[aria-controls="project-picker"]'))?.click();
  });
  phone.addEventListener('change', () => {
    hideHint();
    const modal = sidebar.querySelector('dialog:modal');
    if (modal) modal.close();
    if (phone.matches) {
      if (modal) menu.focus();
      return;
    }
    const wasOpen = document.body.classList.contains('nav-open');
    setMenu(false, false);
    if (wasOpen) (sidebar.querySelector('[aria-current]') ?? sidebar.querySelector('.wordmark')).focus();
  });

  sidebar.addEventListener('click', event => {
    if (phone.matches && event.target.closest('#section-nav :is(a,button), a[href^="#"], [data-page-search]')) setMenu(false, false);
  }, { capture: true });
  initializeProjectPicker();
  const appearance = select('.appearance');
  const trigger = appearance.querySelector('summary');
  function applyTheme(value) {
    const preference = ['light', 'dark'].includes(value) ? value : 'system';
    if (preference === 'system') delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = preference;
    appearance.querySelector(`input[value="${preference}"]`).checked = true;
    const settings = select('#settings-theme');
    if (settings) settings.value = preference;
    trigger.replaceChildren(icon({ light: 'sun', dark: 'moon', system: 'system' }[preference], 19));
    trigger.setAttribute('aria-label', t('Color theme') + ': ' + t(preference[0].toUpperCase() + preference.slice(1)));
  }
  function dismissTheme(focus = false) {
    appearance.open = false;
    if (focus) trigger.focus();
  }
  applyTheme(document.documentElement.dataset.theme);
  appearance.hidden = false;
  document.addEventListener('change', (event) => {
    if (!event.target.matches('#settings-theme, .appearance input')) return;
    const { value } = event.target;
    applyTheme(value);
    try { localStorage.setItem('sonjoo-theme', value); } catch { /* The preference still applies to this page. */ }
  });
  appearance.addEventListener('click', (event) => {
    if (!event.detail) return;
    const option = event.target.closest('label')?.control;
    if (!option) return;
    if (event.target !== option) {
      event.preventDefault();
      option.click();
    }
    dismissTheme(true);
  });
  appearance.addEventListener('keydown', (event) => {
    if (appearance.open && event.key === 'Escape') dismissTheme(true);
  });
  document.addEventListener('click', (event) => { if (!appearance.contains(event.target)) dismissTheme(); });
  appearance.addEventListener('focusout', (event) => {
    if (event.relatedTarget && !appearance.contains(event.relatedTarget)) dismissTheme();
  });
  window.addEventListener('storage', (event) => { if (event.key === 'sonjoo-theme' || event.key === null) applyTheme(event.newValue); });

  getInfo().then(({ version }) => {
    if (!version) return;
    const badge = select('#app-version');
    badge.textContent = `v${version}`;
    badge.hidden = false;
  }).catch(() => {});
  subscribeRun((run) => {
    const link = select('.topline-live');
    link.hidden = run?.status !== 'running';
    if (!link.hidden) {
      link.href = `/activity?${new URLSearchParams({ run: run.runId })}`;
      select('#topline-live-label').textContent = run.source === 'schedule' ? t('Scheduled crawl running') : t('Audit running');
    }
  });
}

function initializeProjectPicker() {
  const trigger = select('[aria-controls="project-picker"]');
  const dialog = select('#project-picker');
  const results = select('#project-results');
  const search = dialog.querySelector('input');
  let sites = [];
  let generation = 0;
  function showSites() {
    const query = search.value.trim().toLowerCase();
    const matches = sites.filter(site => site.domain.toLowerCase().includes(query));
    const links = matches.slice(0, 40).map(({ domain, auditCount }) => {
      const href = '/sites?' + new URLSearchParams({ domain });
      return el('a', { href, 'aria-current': href === select('#project-link').getAttribute('href') ? 'true' : null },
        siteMark(domain), el('bdi', {}, domain), el('small', {}, t(auditCount === 1 ? '{count} audit' : '{count} audits', { count: auditCount })));
    });
    const status = !sites.length ? t('Save an audit to add a site.') : !matches.length ? t('No matching sites.')
      : matches.length > links.length ? t('Showing the first 40 matches. Refine your search to see more.') : '';
    results.replaceChildren(...links);
    if (status) results.append(el('p', { role: 'status' }, status));
    results.scrollTop = 0;
  }
  async function load() {
    const request = ++generation;
    sites = [];
    results.replaceChildren(el('p', { role: 'status' }, t('Loading sites…')));
    try {
      const data = await api('/api/domains');
      if (request !== generation || !dialog.open) return;
      sites = data;
      showSites();
    } catch {
      if (request !== generation || !dialog.open) return;
      results.replaceChildren(el('p', { role: 'alert' }, t('Could not load sites.')),
        el('button', { type: 'button', onclick: load }, t('Retry')));
    }
  }
  trigger.onclick = () => {
    search.value = '';
    dialog.showModal();
    load();
  };
  dialog.querySelector('button').onclick = () => dialog.close();
  search.oninput = () => { if (sites.length) showSites(); };
  search.onkeydown = event => {
    if (event.isComposing) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      dialog.close();
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      results.querySelector('a')?.focus();
    } else if (event.key === 'Enter' && results.childElementCount === 1) results.querySelector('a')?.click();
  };
}

async function initializeRoute() {
  const path = controller.pathname;
  let title = t(select('#topline-route').textContent);
  let tab = path;
  let render;
  const context = { url: controller };
  if (path === '/' && !controller.search) {
    render = async () => (await import('./home.js')).renderHome(main);
  } else if (path === '/' || path === '/run') {
    title = t('New audit');
    tab = '/run';
    render = async () => (await import('./run.js')).renderSetup(main, context);
  } else if (path === '/activity') {
    render = async () => (await import('./run.js')).renderActivity(main, context);
  } else if (path === '/sites') {
    render = async () => (await import('./library.js')).renderSites(main, context);
  } else if (path === '/history') {
    render = async () => (await import('./library.js')).renderLibrary(main, context);
  } else if (path === '/schedules') {
    render = async () => (await import('./library.js')).renderSchedules(main, context);
  } else if (path === '/logs') {
    render = async () => (await import('./logs.js')).renderLogs(main);
  } else if (path === '/tools' || path.startsWith('/tools/')) {
    tab = '/tools';
    render = async () => (await import('./tools.js')).renderTools(main, path);
  } else if (path === '/settings') {
    render = async () => (await import('./settings.js')).renderSettings(main);
  } else if (path === '/donate') {
    wireWallets();
  } else if (path !== '/license') {
    const [, kind, id] = path.split('/');
    title = t('Audit report');
    tab = '/history';
    render = async () => (await import('./report.js')).renderReport(main, { id, retained: kind === 'runs' });
  }
  for (const link of document.querySelectorAll('.sidebar a')) {
    if (link.getAttribute('href') === tab && !link.classList.contains('wordmark')) {
      link.setAttribute('aria-current', tab === path ? 'page' : 'location');
    }
  }
  select('#topline-route').textContent = title;
  document.title = `${title} · Sonjoo`;
  if (render) {
    main.querySelector('.route-loading')?.remove();
    await render();
  }
}

function wireWallets() {
  let latestCopy = 0;
  for (const button of main.querySelectorAll('[data-copy-address]')) {
    button.textContent = t('Copy {network} address', button.dataset);
    button.hidden = false;
    const wallet = document.getElementById(button.dataset.copyAddress);
    const message = button.closest('section').querySelector('[role="status"]');
    button.addEventListener('click', async () => {
      const attempt = ++latestCopy;
      for (const status of main.querySelectorAll('.wallet [role="status"]')) status.textContent = '';
      try {
        await navigator.clipboard.writeText(wallet.textContent);
        if (attempt === latestCopy) message.textContent = t('{network} address copied.', button.dataset);
      } catch {
        if (attempt !== latestCopy) return;
        const range = document.createRange();
        range.selectNodeContents(wallet);
        const selection = getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        message.textContent = t('{network} address selected. Use your device’s copy command.', button.dataset);
      }
    });
  }
}

initializeShell();
initializeRoute().catch((error) => {
  main.replaceChildren(pageHeader({ title: t('Could not open this page'), description: error.message,
    actions: el('a', { class: 'button', href: controller.href }, t('Try again')) }));
});
