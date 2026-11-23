// Regenerate golden results by executing the pinned reference's real rule functions.
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';
const reference=path.resolve(process.env.SEOMATOR_REFERENCE||'../reference');
const require=createRequire(path.join(reference,'package.json'));
const cheerio=require('cheerio');
const {getAllRules}=await import(pathToFileURL(path.join(reference,'dist/index.js')).href);
const defs=[
 ['empty','https://example.com/page','',{}],
 ['baseline','https://example.com/page','<!doctype html><html><head><title>A Practical Guide to Website SEO Auditing</title><meta name="description" content="This is a clear description of an example website auditing guide. It covers technical SEO checks and presents practical findings with useful next steps."><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="canonical" href="https://example.com/page"><link rel="icon" href="/icon.png"></head><body><h1>Website auditing</h1><p>A healthy page.</p></body></html>',{}],
 ['canonical-conflict','https://example.com/Page','<head><title>Short</title><link rel="canonical" href="http://other.example/#section" type="text/html" id="extra"><link rel="canonical" href="/other"></head><body><h1></h1><h1>Second</h1><link rel="canonical" href="/body"><script>window.location.href="/login"; location.replace("/new")</script><meta http-equiv="refresh" content="5;url=/other"></body>',{'link':'<https://example.com/from-header>; rel="canonical"','refresh':'0; url=/next'}],
 ['robots','https://example.com/page','<title>🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀🦀</title><meta name="robots" content="noindex,nofollow,nosnippet,noodp,noydir"><meta name="googlebot" content="max-snippet:0">',{'x-robots-tag':'index,follow'}],
 ['url-parameters','https://example.com/a//a_A?sid=abc&x=1&x=2','<link rel="canonical" href="/relative"><script>window.location="/foo";</script>',{}],
 ['url-search','https://example.com/search?q=rust&utm_source=mail&fbclid=test&a=1&b=2&c=3&d=4','<link rel="canonical" href="http://example.com/search">',{}],
 ['url-unicode','https://example.com/%D8%B3%D9%84%D8%A7%D9%85%20world','<link rel="canonical" href=""><meta http-equiv="refresh" content="0;url=/move"><script>const a=1;</script>',{}],
 ['stop-words','https://example.com/the-best-of-the-world-and-all-of-the-time','<title>SVG example</title><svg><title>Logo</title></svg>',{}],
 ['dynamic-slug','https://example.com/index.php?p=123','<title></title><meta name="description" content=""><meta name="viewport" content=""><link rel="icon" href=""><link rel="canonical" href="https://example.com/index.php?p=123">',{}],
 ['noindex-duplicates','https://example.com/page','<meta name="robots" content="noindex,nofollow"><meta name="robots" content="noindex"><meta name="bingbot" content="noarchive">',{'x-robots-tag':'googlebot: noindex'}],
 ['resources','https://example.com/page','<script src="http://cdn.example.com/x.js"></script><link rel="stylesheet" href="http://cdn.example.com/x.css"><img src="http://example.com/a.png"><script>document.location.href="/x"; location.assign("/y");</script>',{}],
 ['malformed-canonical','https://example.com/page','<link rel="canonical" href="http://[invalid"><meta name="robots" content="index,follow">',{}],
];
const cases=[];
for(const [name,url,html,headers] of defs){
 const ctx={url,html,$:cheerio.load(html),headers,statusCode:200,responseTime:100,cwv:{},links:[],images:[],invalidLinks:[],specialLinks:[],figures:[],inlineSvgs:[],pictureElements:[]};
 const expected=[];
 for(const rule of getAllRules().filter(r=>['core','url','redirect'].includes(r.category))){expected.push(await rule.run(ctx));}
 cases.push({name,url,html,headers,expected});
}
fs.writeFileSync('tests/fixtures/group1-reference.json',JSON.stringify({upstream:'f43ba12d65898cea8f043ec2d87fc413c4ca9e0c',cases},null,2)+'\n');
