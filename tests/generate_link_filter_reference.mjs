// Source oracle: the actual pinned crawler graph builder and link-score functions.
import fs from 'node:fs';
import path from 'node:path';
import {createRequire} from 'node:module';
import {pathToFileURL} from 'node:url';
const ref=path.resolve(process.argv[2]||'../reference');
const output=process.argv[3]||'tests/fixtures/link-score-filter-reference.json';
const require=createRequire(path.join(ref,'package.json'));
const {build}=require('esbuild');const cheerio=require('cheerio');
const temp=path.join(ref,`.link-score-oracle-${process.pid}.mjs`);
try {
 await build({stdin:{contents:`export {Crawler} from './src/crawler/crawler.ts';export {createAuditContext} from './src/crawler/fetcher.ts';export {computeLinkScores,linkScoreSummary} from './src/site/link-score.ts';`,resolveDir:ref,loader:'ts'},bundle:true,platform:'node',format:'esm',packages:'external',outfile:temp});
 const {Crawler,createAuditContext,computeLinkScores,linkScoreSummary}=await import(pathToFileURL(temp));
 const cases=[
  {name:'allow-id-drops-sort-on-anchor',options:{allowQueryParams:['id']},pages:[{url:'https://example.com/?id=1',html:'<a href="/?id=2&sort=asc">Two</a>'},{url:'https://example.com/?id=2',html:'<a href="/?id=1">One</a>'},{url:'https://example.com/?id=3',html:'<a href="/?id=1">One</a>'}]},
  {name:'allow-id-normalizes-canonical',options:{allowQueryParams:['id']},pages:[{url:'https://example.com/?id=1',html:'<a href="/?id=2&sort=asc">Two</a>'},{url:'https://example.com/?id=2',html:'<a href="/?id=1">One</a>'},{url:'https://example.com/?id=3',html:'<link rel="canonical" href="/?id=2&sort=asc"><a href="/?id=1">One</a>'}]},
  {name:'allow-id-normalizes-redirect',options:{allowQueryParams:['id']},pages:[{url:'https://example.com/?id=1',html:'<a href="/?id=3&sort=asc">Alias</a>'},{url:'https://example.com/?id=2',html:'<a href="/?id=1">One</a>'},{url:'https://example.com/?id=3',html:'<a href="/?id=1">One</a>',redirectChain:[{url:'https://example.com/?id=3',statusCode:302},{url:'https://example.com/?id=2&sort=asc',statusCode:200}]}]},
 ];
 for(const spec of cases){const crawler=new Crawler({respectRobots:false,urlFilter:spec.options});crawler.hostname='example.com';crawler.entryUrl=spec.pages[0].url;crawler.results=spec.pages.map(p=>({url:p.url,context:createAuditContext(p.url,{html:p.html,$:cheerio.load(p.html),headers:{},statusCode:200,responseTime:0,...(p.redirectChain&&{redirectChain:p.redirectChain})})}));const site=crawler.buildSiteContext();const scores=computeLinkScores(site);spec.expected={linkScores:Object.fromEntries(scores),linkScoreSummary:linkScoreSummary(site,scores)};}
 fs.writeFileSync(output,JSON.stringify({referenceCommit:'f43ba12d65898cea8f043ec2d87fc413c4ca9e0c',cases},null,2)+'\n');
}finally{fs.rmSync(temp,{force:true});}
