// Execute the actual pinned upstream fetcher. This is verification tooling only.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import {createRequire} from 'node:module';
import {pathToFileURL} from 'node:url';
const [referenceArg,url,output,executable]=process.argv.slice(2);
if(!referenceArg||!url||!output||!executable)throw new Error('Usage: node tests/browser_reference.mjs REFERENCE_DIR URL OUTPUT CHROMIUM');
const reference=path.resolve(referenceArg);
const require=createRequire(path.join(reference,'package.json'));
const {build}=require('esbuild');
const {chromium}=require('playwright');
const launch=chromium.launch.bind(chromium);
chromium.launch=options=>launch({...options,channel:undefined,executablePath:executable});
const temp=fs.mkdtempSync(path.join(os.tmpdir(),'seo-browser-reference-'));
let closeBrowser;
try{
 const outfile=path.join(temp,'entry.mjs');
 const result=await build({stdin:{contents:`export {fetchPageWithPlaywright,closeBrowser,getBrowser} from ${JSON.stringify(path.join(reference,'src/crawler/playwright-fetcher.ts'))};`,resolveDir:reference,loader:'ts'},bundle:true,platform:'node',format:'esm',packages:'external',outfile,metafile:true});
 const packages=new Set(['web-vitals','axe-core','playwright']);
 for(const output of Object.values(result.metafile.outputs))for(const item of output.imports){if(item.external&&!item.path.startsWith('node:')&&!item.path.startsWith('/'))packages.add(item.path.startsWith('@')?item.path.split('/').slice(0,2).join('/'):item.path.split('/')[0]);}
 for(const pkg of packages){const target=path.join(temp,'node_modules',pkg);fs.mkdirSync(path.dirname(target),{recursive:true});fs.symlinkSync(path.join(reference,'node_modules',pkg),target,'dir');}
 const source=await import(pathToFileURL(outfile).href);closeBrowser=source.closeBrowser;
 const desktop=await source.fetchPageWithPlaywright(url,10000,{simulateInteraction:true});
 const mobile=await source.fetchPageWithPlaywright(url,10000,{mobile:true,probes:[],coverage:false});
 const version=(await source.getBrowser()).version();
 fs.writeFileSync(output,JSON.stringify({referenceCommit:'f43ba12d65898cea8f043ec2d87fc413c4ca9e0c',chromiumVersion:version,url,...desktop,mobileHtml:mobile.html},null,2)+'\n');
 console.log(JSON.stringify({chromiumVersion:version,cwv:desktop.cwv,assets:desktop.assets.length,probes:Object.keys(desktop.probes||{})}));
}finally{await closeBrowser?.();fs.rmSync(temp,{recursive:true,force:true});}
