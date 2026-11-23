// Capture the exact localeCompare operations used by the pinned external-link collector.
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const reference=path.resolve(process.argv[2]??path.join(root,'../reference'));
const commit=execFileSync('git',['rev-parse','HEAD'],{cwd:reference,encoding:'utf8'}).trim();
if(commit!==fs.readFileSync(path.join(root,'reference/COMMIT'),'utf8').trim())throw Error('Reference commit mismatch');
const source=fs.readFileSync(path.join(reference,'src/site/external-links.ts'),'utf8');
if(!source.includes('a.localeCompare(b)')||!source.includes('a.url.localeCompare(b.url)'))throw Error('Pinned comparison call sites changed');
const resolved=new Intl.Collator().resolvedOptions();
if(resolved.locale!=='en-US'||resolved.sensitivity!=='variant'||resolved.ignorePunctuation||resolved.numeric||resolved.caseFirst!=='false')throw Error('Reference runtime locale defaults changed: '+JSON.stringify(resolved));
const paths=['a','A','aa','AA','aA','Aa','b','B','0','00','01','1','10','2','9','a-1','a_1','a.1','a/1','a:1','a!1','a~1','a+1','a@1','a$1','a%2fB','a%2FB','%41','%61','z','Z','café','cafe\u0301','é','É','Å','å','ß','ss','İ','ı','東京','فارسی','中文','ａ','😀','🤷','œ','æ','Ł','ø','K','ﬀ'];
for(let code=32;code<=126;code++)paths.push('x'+String.fromCharCode(code)+'y');
const strings=[...new Set([
 ...paths.map(value=>new URL('https://example.com/'+value).href),
 ...['q=a','q=A','Q=a','q=10','q=2','a=1&b=2','b=2&a=1','q=a+b','q=a%20b','q=%2f','q=%2F'].map(query=>'https://example.com/?'+query),
 'http://example.com/a','https://example.com/a','https://a.example.com/a','https://b.example.com/a','https://xn--caf-dma.example/a','https://example.com:8443/a',
 // Direct Unicode additionally verifies normalization and tertiary weights, before URL encoding.
 ...['é','e\u0301','É','E\u0301','Å','A\u030a','ß','ss','İ','ı','東京','فارسی','😀','🤷','æ','Æ','œ','Œ','ø','Ø','Ł','ł','a','A','ａ','K','K','k'].map(value=>'https://example.com/'+value),
])];
const comparisons=[];for(const left of strings)for(const right of strings)comparisons.push(Math.sign(left.localeCompare(right)));
const output={referenceCommit:commit,node:process.versions.node,icu:process.versions.icu,resolved,strings,comparisons,sorted:[...strings].sort((left,right)=>left.localeCompare(right))};
fs.writeFileSync(path.join(root,'tests/fixtures/collation-reference.json'),JSON.stringify(output,null,2)+'\n');
console.log(JSON.stringify({strings:strings.length,pairs:comparisons.length,locale:resolved.locale,icu:process.versions.icu}));
