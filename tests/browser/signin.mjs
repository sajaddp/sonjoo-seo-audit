import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createInterface } from 'node:readline';
import { once } from 'node:events';

let expired = false, logins = 0, foreign = 0, visits = 0;
const outside = createServer((_, res) => { foreign++; res.end('Outside'); });
outside.listen(0, '127.0.0.1');
await once(outside, 'listening');
const site = createServer((req, res) => {
  res.setHeader('content-type', 'text/html');
  if (req.url === '/redirect') {
    res.writeHead(302, { location: 'http://127.0.0.1:' + outside.address().port });
    return res.end();
  }
  if (req.url === '/signin' && req.method === 'POST') {
    logins++;
    res.writeHead(303, { 'set-cookie': 'fixture=private-value; HttpOnly; SameSite=Strict; Path=/', location: '/' });
    return res.end();
  }
  if (!req.headers.cookie?.includes('fixture=private-value') || (req.url === '/next' && !expired)) {
    if (req.url === '/next') expired = true;
    res.setHeader('set-cookie', 'fixture=; Max-Age=0; Path=/');
    return res.end('<form action="/signin" method="post"><input type=password></form><script>document.forms[0].submit()</script>');
  }
  if (req.url === '/first') visits++;
  res.setHeader('x-robots-tag', 'noindex');
  res.setHeader('set-cookie', 'consent=1; Path=/');
  res.end('<nav id="account">Private 1</nav>');
});
site.listen(0, '127.0.0.1');
await once(site, 'listening');
const url = 'http://127.0.0.1:' + site.address().port;
const runner = await readFile(new URL('../../src/browser/signin.mjs', import.meta.url), 'utf8');
const child = spawn(process.execPath, ['--input-type=module', '--eval', runner], { cwd: new URL('.', import.meta.url) });
const send = message => child.stdin.write(JSON.stringify(message) + '\n');
const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
const next = async () => {
  const { value } = await lines.next();
  assert(value);
  assert(!value.includes('private-value'));
  return JSON.parse(value);
};
const timer = setTimeout(() => child.kill(), 30000);
try {
  send({ url, marker: '#account', headless: true, executable: process.env.CHROMIUM_PATH, address: '127.0.0.1', timeout: 5000 });
  assert((await next()).ready);
  for (const path of ['/first', '/next']) {
    send({ url: url + path });
    assert((await next()).waiting);
    assert.equal((await next()).waiting, false);
    const result = await next();
    assert.equal(result.html, '<nav id="account">Private 1</nav>');
    assert.equal(result.headers['x-robots-tag'], 'noindex');
    assert(!('set-cookie' in result.headers));
  }
  assert.equal(visits, 1);
  assert.equal(logins, 2);
  send({ url: url + '/redirect' });
  assert((await next()).waiting);
  assert.equal((await next()).waiting, false);
  assert.deepEqual(await next(), { excluded: true });
  send({ url: url + '/next' });
  assert.equal((await next()).status, 200);
  child.stdin.end();
  await once(child, 'exit');
  assert.equal(foreign, 0);
} finally {
  clearTimeout(timer);
  child.kill();
  site.close();
  outside.close();
}
