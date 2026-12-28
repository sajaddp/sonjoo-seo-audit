import '../studio/src/studio.css';
import { mount, flushSync } from 'svelte';
import Rail from '../studio/src/Rail.svelte';
import { translated, t } from './locale.js';
import { el, getInfo, pageHeader } from './core.js';
import Topline from '../studio/src/Topline.svelte';

const select = (query) => document.querySelector(query);
const main = select('#route-content');
const controller = new URL(location.href);

function initializeShell() {
  // Translate the fixed shell before any report or user-supplied content is inserted.
  if (translated) {
    const shell = '.skip-link, .sidebar, .workbench-footer a';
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
  const target = select('.topline');
  mount(Topline, { target, props: { title: target.dataset.title } });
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
  getInfo().then(({ version }) => {
    if (!version) return;
    const badge = select('#app-version');
    badge.textContent = `v${version}`;
    badge.hidden = false;
  }).catch(() => {});
}

async function initializeRoute() {
  const path = controller.pathname;
  let title = select('#topline-route').textContent;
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
    render = async () => mount((await import('../studio/src/tools/Tools.svelte')).default, { target: main, props: { path } });
  } else if (path === '/settings') {
    render = async () => mount((await import('../studio/src/Settings.svelte')).default, { target: main });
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
