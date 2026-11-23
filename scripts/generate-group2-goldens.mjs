// Regenerate native rule goldens by executing the MIT-licensed pinned reference.
// Usage: node scripts/generate-group2-goldens.mjs ../reference
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath,pathToFileURL} from 'node:url';
import {execFileSync} from 'node:child_process';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const reference=path.resolve(process.argv[2]||path.join(root,'.reference'));
const expected=fs.readFileSync(path.join(root,'reference/COMMIT'),'utf8').trim();
const actual=execFileSync('git',['rev-parse','HEAD'],{cwd:reference,encoding:'utf8'}).trim();
if(expected!==actual)throw new Error(`Reference commit mismatch: ${actual}`);
const {getRuleById}=await import(pathToFileURL(path.join(reference,'dist/index.js')));
const {load}=await import(pathToFileURL(path.join(reference,'node_modules/cheerio/dist/esm/index.js')));
const output = path.join(root, 'tests/fixtures/group2-golden.json');
const fixture = JSON.parse(fs.readFileSync(output, 'utf8'));
for (const current of fixture.cases) {
  const context = {
    url: current.url,
    $: load(current.html),
    html: current.html,
    headers: current.headers ?? {},
    statusCode: 200,
    responseTime: 20,
    links: [],
    images: [],
    internalLinks: [],
    externalLinks: [],
    robotsTxtContent: current.robots,
    redirectChain: [],
  };
  current.expected = await getRuleById(current.id).run(context);
}
fixture.referenceCommit = actual;
fs.writeFileSync(output, JSON.stringify(fixture, null, 2) + '\n');
console.log(`Recorded ${fixture.cases.length} exact rule goldens at ${actual}.`);
