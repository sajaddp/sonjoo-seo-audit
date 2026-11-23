// Regenerate with: node scripts/group3-reference-oracle.mjs <parent-of-reference-and-rust-checkouts>
// Source oracle: seo-skills/seo-audit-skill (MIT); revision is checked below.
import { createRequire } from 'node:module';
import {writeFileSync} from 'node:fs';
import {resolve} from 'node:path';
import {execFileSync} from 'node:child_process';
const root=resolve(process.argv[2] || '..');
const pin='f43ba12d65898cea8f043ec2d87fc413c4ca9e0c';
if(execFileSync('git',['-C',root+'/reference','rev-parse','HEAD'],{encoding:'utf8'}).trim()!==pin) throw new Error('Reference checkout does not match pinned commit '+pin);
const require=createRequire(root+'/reference/package.json');
const cheerio=require('cheerio');
const {getAllRules}=await import(root+'/reference/dist/index.js');
const cases=[
 {name:'minimal',url:'http://127.0.0.1:1/',html:'<!doctype html><html><head><title>Fixture</title></head><body><p>Fixture</p></body></html>',headers:{},images:[],links:[],cookies:[]},
 {name:'headers',url:'https://127.0.0.1:1/',html:'<!doctype html><html><head><title>Fixture</title><style>body{color:red}</style></head><body><input onpaste="log(event)"><input type="password" onpaste="event.preventDefault()"></body></html>',headers:{'strict-transport-security':'max-age=31536000; includeSubDomains; preload','content-security-policy':"default-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'",'x-frame-options':'DENY','x-content-type-options':'nosniff','cross-origin-opener-policy':'same-origin; report-to="coop"','content-encoding':'gzip','cache-control':'no-cache','referrer-policy':'same-origin','permissions-policy':'camera=(), microphone=()'},images:[],links:[],cookies:[]},
 {name:'bad-media',url:'http://127.0.0.1:1/',html:'<!doctype html><html><head><title>Fixture</title><script src="https://cdn.jsdelivr.net/react.js"></script></head><body><img src="red-shoes.jpg" alt="photo" width="500" height="300" loading="lazy"><figure><picture><source type="image/webp" srcset="shoes.webp"></picture></figure><a href="ftp://external.invalid/">Click</a><a href="  /about  "> Read more </a><form action="http://elsewhere.invalid/" method="post"><input type="password"></form></body></html>',headers:{},images:[{src:'red-shoes.jpg',alt:'photo',hasAlt:true,width:'500',height:'300',isLazyLoaded:true}],links:[],cookies:[]}
];
cases.push(
 {name:'security-offenders',url:'https://127.0.0.1:1/',html:`<!doctype html><html><head><title>Fixture</title><script src="http://elsewhere.invalid/script.js"></script><link rel="stylesheet" href="//cdn.invalid/styles.css"><meta name="referrer" content="unsafe-url"></head><body><a href="https://evil.invalid/" target="_blank">Sign in with Google</a><form method="post" action="http://elsewhere.invalid/"><input type="password" onpaste="return false"></form><script>var secret='AKIA0123456789ABCDEF';</script></body></html>`,headers:{'content-security-policy':"script-src * 'unsafe-inline' 'unsafe-eval'",'x-frame-options':'ALLOW-FROM https://other.invalid','x-content-type-options':'invalid','x-powered-by':'PHP/8.1.2','server':'nginx/1.2','cross-origin-opener-policy':'unsafe-none','strict-transport-security':'max-age=3600','feature-policy':"camera 'none'"},images:[],links:[],cookies:[{name:'sid',httpOnly:false,secure:false,sameSite:'None',maxAge:401*86400}]},
 {name:'render-measurements',url:'https://127.0.0.1:1/',html:'<!doctype html><html><head><title>Fixture</title><style>body{color:red}</style><script>const x=1;</script></head><body></body></html>',headers:{},images:[],links:[],cookies:[],cwv:{lcp:2500,cls:0.3,fcp:1500,ttfb:1900,inp:8,inpSynthetic:true},assets:[{url:'https://127.0.0.1:1/app.js',resourceType:'script',statusCode:200,headers:{'content-length':'30000','content-type':'text/javascript'}},{url:'https://cdn.invalid/base.css',resourceType:'stylesheet',statusCode:200,headers:{'content-type':'text/css'}},{url:'https://127.0.0.1:1/huge.bmp',resourceType:'image',statusCode:200,headers:{'content-length':'512000','content-type':'image/bmp','cache-control':'max-age=60'}}],probes:{imageSizing:[{src:'https://127.0.0.1:1/huge.bmp',naturalWidth:2000,naturalHeight:2000,width:200,height:200}]},coverage:{js:[{url:'https://127.0.0.1:1/app.js',totalBytes:300000,unusedBytes:280000}],css:[{url:'https://cdn.invalid/base.css',totalBytes:3000,unusedBytes:100}]}},
 {name:'font-dom-css',url:'http://127.0.0.1:1/',html:'<!doctype html><html><head><title>Fixture</title><link rel="stylesheet" href="https://fonts.googleapis.com/css?family=Test">'+Array.from({length:7},(_,i)=>`<link rel="stylesheet" href="${i}.css">`).join('')+'<style>@font-face{font-family:Test;src:url(test.woff2)}\n'+('body {\n    color: red;\n}\n'.repeat(100))+'</style></head><body><div>'+('<span>Item</span>'.repeat(70))+'</div><script src="jquery-1.0.js"></script><script src="jquery-2.0.js"></script><script>regeneratorRuntime(); //# sourceMappingURL=app.js.map</script></body></html>',headers:{},images:[],links:[],cookies:[]}
);
cases.push({name:'script-literals',url:'http://127.0.0.1:1/',html:`<html><head><style>.x > .y { color: red; }</style></head><body><div id="root"></div><script>document.getElementById('root').innerHTML = '<h1>Hello & world</h1>'; if (1 < 2) console.log('ok');</script></body></html>`,headers:{},images:[],links:[],cookies:[]});
let output=[];
for(const spec of cases){const ctx={...spec,$:cheerio.load(spec.html),cwv:spec.cwv??{},statusCode:200,responseTime:0,invalidLinks:[],specialLinks:[],figures:[],inlineSvgs:[],pictureElements:[]};
// Keep derived arrays consistent with the native parser, while images use explicit raw fixture URLs to avoid network.
ctx.figures=ctx.$('figure').map((_,e)=>({hasFigcaption:ctx.$(e).find('figcaption').length>0,imageCount:ctx.$(e).find('img').length})).get();
ctx.pictureElements=ctx.$('picture').map((_,e)=>({hasImgFallback:ctx.$(e).find('img').length>0,sourceCount:ctx.$(e).find('source').length,sourceTypes:ctx.$(e).find('source').map((_,s)=>ctx.$(s).attr('type')).get()})).get();
ctx.invalidLinks=ctx.$('a[href]').toArray().filter(e=>{const h=ctx.$(e).attr('href');return !h||h==='#'||h.startsWith('javascript:')}).map(e=>({href:ctx.$(e).attr('href')||'',reason:ctx.$(e).attr('href')?.startsWith('javascript:')?'javascript':'empty',text:ctx.$(e).text().trim()}));
let results=[];
for(const rule of getAllRules().filter(r=>['images','links','perf','security'].includes(r.category))){if(['security-https-redirect','links-external-valid','links-broken-internal','links-redirect-chains'].includes(rule.id))continue;
try{results.push(await rule.run(ctx));}catch(e){results.push({ruleId:rule.id,exception:String(e)});}}
output.push({spec,results});}
writeFileSync(root+'/seo-audit-with-rust/tests/fixtures/group3-oracle.json',JSON.stringify(output,null,2)+'\n');
console.log(output.map(c=>[c.spec.name,c.results.length]));
