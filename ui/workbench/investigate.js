import { flushSync, mount } from 'svelte';
import Explorer from '../studio/src/explorer/Explorer.svelte';

export function renderInventory(host, context) {
  host.replaceChildren();
  const explorer = mount(Explorer, { target: host, props: { context } });
  flushSync();
  return { openHash: explorer.openHash, leave: explorer.leave };
}

export async function renderComparison(host, context, crawl) {
  const { default: Comparison } = await import('../studio/src/explorer/Comparison.svelte');
  host.replaceChildren();
  const comparison = mount(Comparison, { target: host, props: { context, crawl } });
  flushSync();
  if (crawl) context.refreshComparison = comparison.refresh;
  await comparison.start();
}
