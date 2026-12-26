import assert from 'node:assert/strict';
import { directoryWindow } from '../../ui/workbench/architecture-graph.js';

assert.equal(directoryWindow([]).children.size, 0);
const nodes = ['/', '/news/a', '/news/b', '/a/b/c/d/e/f/g/h/page',
  ...Array.from({ length: 9996 }, (_, index) => '/products/' + index)].map(path => ({ url: 'https://example.test' + path }));
const root = directoryWindow(nodes);
assert.equal(root.children.get('Pages here').urls.length, 1);
assert.equal(root.children.get('news/').urls.length, 2);
assert.equal(root.children.get('products/').urls.length, 9996);
function check(branch, depth = 0) {
  assert(depth <= 7);
  if (!branch.children.size) return branch.urls.length;
  const count = [...branch.children.values()].reduce((sum, child) => sum + check(child, depth + 1), 0);
  assert.equal(count, branch.urls.length);
  return count;
}
assert.equal(check(root), 10000);

import { discoveryWindow, crawlBranches, architectureLayout } from '../../ui/workbench/architecture-graph.js';
const pages = [
  { url: 'a', firstDiscovery: { source: 'entry' } },
  { url: 'b', firstDiscovery: { source: 'sitemap' } },
  { url: 'c', depth: 8, firstDiscovery: { source: 'link', parent: 'b' } },
  { url: 'd', firstDiscovery: { source: 'link', outsideWindow: true } },
  { url: 'e' },
];
const links = [['a','c'],['b','c'],['c','a']].map(([sourceUrl,targetUrl]) => ({sourceUrl,targetUrl,followed:1}));
const recorded = discoveryWindow(pages,links);
assert.equal(recorded.get('c').pathParent,'b');
assert.match(recorded.get('d').pathSource,/outside/);
assert.match(recorded.get('e').pathSource,/not recorded/);
const branch = crawlBranches([...recorded.values()]);
assert.equal(check(branch),5);
assert.deepEqual(branch.children.get('b').urls,['b','c']);
const explored = discoveryWindow(pages,links,'a');
assert.equal(explored.get('c').pathParent,'a');
assert.equal(explored.get('c').depth,8);
assert.match(explored.get('b').pathSource,/unknown/);
assert.equal(architectureLayout('crawl',[...recorded.values()],links).edges[0].sourceUrl,'b');
assert.equal(pages[2].firstDiscovery.parent,'b');
