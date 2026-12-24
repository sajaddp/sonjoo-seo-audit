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
