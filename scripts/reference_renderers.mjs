/** Build a renderer adapter from the pinned reference without changing its source.
 * Usage: node scripts/reference_renderers.mjs /absolute/reference/path
 */
import { resolve, dirname, join } from 'node:path';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
const reference = resolve(process.argv[2] || '../reference');
const require = createRequire(join(reference, 'package.json'));
const { build } = await import(pathToFileURL(require.resolve('esbuild')).href);
const file = path => pathToFileURL(join(reference, path)).pathname;
const imports = [
  `import '${file('src/rules/loader.ts')}';`,
  `import {renderJsonReport} from '${file('src/reporters/json.ts')}';`,
  `import {renderHtmlReport} from '${file('src/reporters/html-reporter.ts')}';`,
  `import {renderMarkdownReport} from '${file('src/reporters/markdown-reporter.ts')}';`,
  `import {renderLlmReport} from '${file('src/reporters/llm-reporter.ts')}';`,
  `import {renderTerminalReport} from '${file('src/reporters/terminal.ts')}';`,
  `import fs from 'node:fs';`,
  `const result=JSON.parse(fs.readFileSync(process.argv[2],'utf8'));`,
  `const format=process.argv[3];`,
  `if(process.argv[4]==='live')for(const c of result.categoryResults)for(const r of c.results){const key=r.ruleId==='security-x-frame-options'?'hasFrameAncestors':r.ruleId==='crawl-sitemap-lastmod'?'mostCommonDate':null;if(!key||key in r.details)continue;const before=key==='hasFrameAncestors'?'pageUrl':'mostCommonDateCount';const details={};for(const [k,v]of Object.entries(r.details)){if(k===before)details[key]=undefined;details[k]=v;}if(!(key in details))details[key]=undefined;r.details=details;}`,
  `let output;`,
  `if(format==='console'){const lines=[];const old=console.log;console.log=(...args)=>lines.push(args.join(' '));try{renderTerminalReport(result);}finally{console.log=old;}output=lines.join(String.fromCharCode(10));}`,
  `else if(format==='json')output=renderJsonReport(result);`,
  `else if(format==='html')output=renderHtmlReport(result);`,
  `else if(format==='markdown')output=renderMarkdownReport(result);`,
  `else if(format==='llm')output=renderLlmReport(result);`,
  `else throw new Error('Unknown format '+format);`,
  `process.stdout.write(output);`,
].join('\n');
await build({
  stdin: { contents: imports, resolveDir: reference, sourcefile: 'parity-renderer-adapter.mjs' },
  outfile: join(reference, 'dist/parity-renderer.mjs'),
  bundle: true, platform: 'node', format: 'esm', target: 'node20', packages: 'external',
  plugins: [{ name: 'upstream-inline-fonts', setup(build) {
    build.onResolve({ filter: /\.woff2\?inline$/ }, args => ({ path: require.resolve(args.path.replace(/\?inline$/, ''), { paths: [args.resolveDir] }), namespace: 'inline-font' }));
    build.onLoad({ filter: /.*/, namespace: 'inline-font' }, args => ({ contents: `export default ${JSON.stringify('data:font/woff2;base64,' + readFileSync(args.path).toString('base64'))};`, loader: 'js' }));
  } }],
});
console.log(join(reference, 'dist/parity-renderer.mjs'));
