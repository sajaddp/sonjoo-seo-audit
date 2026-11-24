// Execute the pinned CLI against one real site and retain fractional-setting evidence.
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';
import {fileURLToPath} from 'node:url';
const exec=promisify(execFile);
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..');
const reference=path.resolve(process.argv[2]??path.join(root,'../reference'));
const {stdout:commit}=await exec('git',['rev-parse','HEAD'],{cwd:reference});
if(commit.trim()!==(await fs.readFile(path.join(root,'reference/COMMIT'),'utf8')).trim())throw Error('Reference commit mismatch');
const temp=await fs.mkdtemp(path.join(os.tmpdir(),'seo-fraction-config-'));
let requests=[],active=0,maxActive=0,delay=30;
const server=http.createServer((request,response)=>{requests.push({method:request.method,path:request.url});active++;maxActive=Math.max(active,maxActive);const html=request.url==='/'?'<title>Useful page</title><a href="/a">A</a><a href="/b">B</a><a href="/c">C</a><a href="/d">D</a>':'<title>Useful subpage</title><p>Useful content</p>';const body=request.url==='/robots.txt'?'User-agent: *\nAllow: /\n':request.url==='/sitemap.xml'?'Not found':html;setTimeout(()=>{response.writeHead(request.url==='/sitemap.xml'?404:200,{'Content-Type':request.url==='/robots.txt'?'text/plain':'text/html'});response.end(body);active--;},['/','/robots.txt','/sitemap.xml'].includes(request.url)?0:delay);});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const url=`http://127.0.0.1:${server.address().port}/`;
const cases=[{name:'fractional-pages-workers',crawl:true,config:'max_pages=1.5\nconcurrency=1.5\nper_host_concurrency=1.5'},{name:'fractional-host-workers',crawl:true,config:'max_pages=5\nconcurrency=3\nper_host_concurrency=1.5'},{name:'fractional-single-timeout',crawl:false,config:'timeout_ms=1000.5'},{name:'fractional-crawl-timeout',crawl:true,config:'timeout_ms=1000.5'},{name:'fractional-crawl-deadline',crawl:true,config:'max_duration_s=0.5\nmax_pages=10\nconcurrency=1',delay:350}];
const output=[];
try{for(const testcase of cases){requests=[];active=0;maxActive=0;delay=testcase.delay??30;const config=path.join(temp,testcase.name+'.toml');await fs.writeFile(config,`[crawler]\ndelay_ms=0\nper_host_delay_ms=0\n${testcase.config}\n[rules]\nenable=['core-title-present']\n[output]\nsave=false\n`);const args=[path.join(reference,'dist/cli.js'),'audit',url,'--config',config,'--format','json','--no-save','--fail-under','0',...(testcase.crawl?['--crawl']:[])];const start=performance.now();let response;try{response={code:0,...await exec(process.execPath,args,{cwd:temp,env:{...process.env,SEOMATOR_HOME:temp},timeout:20000,maxBuffer:4*1024*1024})};}catch(error){response={code:error.code,stdout:error.stdout??'',stderr:error.stderr??'',message:error.message};}let result;try{result=JSON.parse(response.stdout);}catch{result={raw:response.stdout};}output.push({...testcase,code:response.code,elapsedMs:Math.round(performance.now()-start),maxActive,requests,result,stderr:response.stderr});}await fs.writeFile(path.join(root,'tests/fixtures/fractional-config-reference.json'),JSON.stringify({referenceCommit:commit.trim(),cases:output},null,2)+'\n');console.log(JSON.stringify(output.map(item=>({name:item.name,code:item.code,maxActive:item.maxActive,pages:item.result.crawledPages,run:item.result.run,requests:item.requests.length})),null,2));}finally{server.closeAllConnections();await new Promise(resolve=>server.close(resolve));await fs.rm(temp,{recursive:true,force:true});}
