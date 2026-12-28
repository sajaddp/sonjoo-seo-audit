import { mount } from 'svelte';
import { api, el } from './core.js';
import { address, isImage } from '../studio/src/start/captures.js';
import TaskCheck from '../studio/src/start/TaskCheck.svelte';

export async function archivedImage(endpoint, value) {
  const url = address(value);
  if (!url) return;
  const { items } = await api(endpoint + '?' + new URLSearchParams({ replay: 1, url }));
  const item = items.find(entry => entry.url === url && entry.state === 'saved' && entry.kind.startsWith('warc-') && isImage(entry));
  if (!item) return;
  const image = el('img', { src: endpoint + '?resource=' + item.id, alt: 'Archived social image' });
  await image.decode();
  return image;
}

export function taskCheck(html, url, incomplete, task = {}) {
  const panel = document.createElement('div');
  mount(TaskCheck, { target: panel, props: { html, url, incomplete, task } });
  return panel;
}
