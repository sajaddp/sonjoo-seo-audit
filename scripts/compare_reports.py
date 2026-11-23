#!/usr/bin/env python3
"""Differential report evidence for the pinned reference and native Rust implementation.

Both CLI programs hit identical controlled sites in this process namespace.
A second comparison renders the SAME raw reference result in both implementations,
separating renderer differences from measurement/rule differences. Every raw output
is retained. --strict fails on any semantic or structural renderer difference.
"""
import argparse, html, json, os, pathlib, re, socket, subprocess, sys, tempfile, time
import urllib.request, xml.etree.ElementTree as ET
from html.parser import HTMLParser
ROOT = pathlib.Path(__file__).resolve().parents[1]
FORMATS = ('json', 'html', 'markdown', 'llm', 'console')
EXT = dict(json='json', html='html', markdown='md', llm='xml', console='txt')


def command(args, cwd, env, *, allowed=(0,), timeout=240):
    run = subprocess.run(list(map(str, args)), cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
    if run.returncode not in allowed:
        raise RuntimeError(f'{args!r}: exit {run.returncode}\n{run.stdout[-1500:]}\n{run.stderr[-1500:]}')
    return run


def differences(a, b, path=''):
    """Retain the actual differing values. No field is silently discarded."""
    if type(a) is not type(b):
        return [{'path': path or '/', 'reference': a, 'rust': b}]
    if isinstance(a, dict):
        out = []
        for key in sorted(a.keys() | b.keys()):
            current = f'{path}/{key}'
            if key not in a or key not in b:
                out.append({'path': current, 'referencePresent': key in a, 'rustPresent': key in b,
                            'reference': a.get(key), 'rust': b.get(key)})
            else:
                out.extend(differences(a[key], b[key], current))
        return out
    if isinstance(a, list):
        out = []
        for index in range(max(len(a), len(b))):
            current = f'{path}/{index}'
            if index >= len(a) or index >= len(b):
                out.append({'path': current, 'reference': a[index] if index < len(a) else None,
                            'rust': b[index] if index < len(b) else None})
            else:
                out.extend(differences(a[index], b[index], current))
        return out
    return [] if a == b else [{'path': path or '/', 'reference': a, 'rust': b}]


class ReportHTML(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.cards, self.queue, self.headings, self.categories = [], [], [], []
        self.stack, self.title, self.current_heading = [], '', None
        self.scripts, self.styles, self.fonts = 0, 0, 0
        self.footer, self.current_card = [], None
        self.text_fields, self.page_options = {}, []
        self.sections, self.summaries = [], []

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs); classes = attrs.get('class', '').split()
        node = dict(tag=tag, attrs=attrs, classes=classes)
        if tag not in ('area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'param', 'source', 'track', 'wbr'):
            self.stack.append(node)
        if tag == 'section' and 'category-progress-section' in classes:
            section=dict(id=attrs.get('id'),text='',parts=[]);node['section']=section;self.sections.append(section)
        if tag=='summary':
            summary=dict(text='');node['summary']=summary;self.summaries.append(summary)
        if tag == 'script': self.scripts += 1
        if tag == 'style': self.styles += 1
        if 'rule-card' in classes:
            card = dict(ruleId=attrs.get('data-rule-id'), status=attrs.get('data-status'), message='', name='', description='', fix='', pageBits=attrs.get('data-pages',''))
            node['card'] = card; self.cards.append(card)
        if tag == 'tr' and 'issue-row' in classes and 'data-rule-id' in attrs:
            row=dict(ruleId=attrs['data-rule-id'], status=attrs.get('data-status'), headline='', category='', points=''); node['queue']=row; self.queue.append(row)
        if tag == 'section' and attrs.get('id', '').startswith('category-'):
            self.categories.append(attrs['id'][9:])
        for key in ('header-brand-product','score-value','score-verdict','score-next','score-cap','score-facts','fb-say','issues-summary-title'):
            if key in classes:
                capture=dict(key=key,text='');node.setdefault('captures',[]).append(capture);self.text_fields.setdefault(key,[]).append(capture)
        if tag=='option' and any(n['attrs'].get('id')=='url-filter' for n in self.stack):
            option=dict(value=attrs.get('value'),text='');node['option']=option;self.page_options.append(option)
        if re.fullmatch(r'h[1-6]', tag):
            heading = dict(level=int(tag[1]), text=''); node['heading'] = heading; self.headings.append(heading)

    def handle_endtag(self, tag):
        for i in range(len(self.stack)-1, -1, -1):
            if self.stack[i]['tag'] == tag:
                del self.stack[i:]; break

    def handle_data(self, data):
        if any(n['tag'] == 'title' for n in self.stack): self.title += data
        for n in self.stack:
            if 'heading' in n: n['heading']['text'] += data
            for field in ('section','summary'):
                if field in n:
                    n[field]['text']+=data
                    if field=='section' and data.strip():n[field]['parts'].append(' '.join(data.split()))
        for n in self.stack:
            for capture in n.get('captures',[]):capture['text']+=data
            if 'option' in n:n['option']['text']+=data
        classes={c for node in self.stack for c in node['classes']}
        for class_,field in [('rule-message','message'),('rule-title','name'),('rule-description','description'),('rule-fix-text','fix')]:
            if class_ in classes:
                for node in reversed(self.stack):
                    if 'card' in node:node['card'][field]+=data;break
        for class_,field in [('issue-row-text','headline'),('issue-row-category','category'),('fb-num','points')]:
            if class_ in classes:
                for node in reversed(self.stack):
                    if 'queue' in node:node['queue'][field]+=data;break
        if any(n['tag'] == 'footer' for n in self.stack): self.footer.append(data)
        self.fonts += data.count('data:font/woff2;base64,')

    def signature(self):
        return dict(title=self.title.strip(), categories=self.categories,
                    headings=[dict(h, text=h['text'].strip()) for h in self.headings],
                    cards=sorted(self.cards, key=lambda c:(c['ruleId'] or '', c['status'] or '', c['message'])),
                    fixQueue=self.queue, scripts=self.scripts, styles=self.styles,
                    embeddedFontFaces=self.fonts, footer=' '.join(' '.join(self.footer).split()),
                    textFields={key:[' '.join(capture['text'].split()) for capture in captures] for key,captures in self.text_fields.items()},
                    pageFilterOptions=self.page_options,extraSections=[dict(id=x['id'],text='|'.join(x['parts'])) for x in self.sections],foldedSummaries=[' '.join(x['text'].split()) for x in self.summaries])


def md_unescape(value):
    return html.unescape(re.sub(r'\\([|\\`*_{}\[\]()#+\-.!])', r'\1', value))


def signature(fmt, text):
    if fmt == 'json': return json.loads(text)
    if fmt == 'html':
        parser=ReportHTML(); parser.feed(text); return parser.signature()
    if fmt == 'markdown':
        issues=[]
        for match in re.finditer(r'^### ([^\n]+)\n(.*?)(?=^### |^## |\Z)',text,re.M|re.S):
            body=match.group(2)
            def value(label):
                found=re.search(r'^- \*\*'+label+r':\*\* (.*)$',body,re.M)
                return md_unescape(found.group(1)) if found else None
            issues.append(dict(ruleId=md_unescape(match.group(1)),category=value('Category'),status=value('Status'),message=value('Message'),page=value('Page'),affects=value('Affects'),details=[md_unescape(x) for x in re.findall(r'^  - (.*)$',body,re.M)]))
        return dict(headings=re.findall(r'^#{1,2} (.*)$',text,re.M),
                    categoryRows=[md_unescape(line) for line in text.splitlines() if line.startswith('| ')],
                    issues=issues, score=(re.search(r'\*\*(\d+)/100\*\*',text).group(1) if re.search(r'\*\*(\d+)/100\*\*',text) else None))
    if fmt == 'llm':
        tree=ET.fromstring(text)
        # Nonce names intentionally differ on every render. Raw outputs and nonces are retained separately.
        nonce=tree.attrib.get('nonce')
        def element(e):
            return dict(tag=re.sub(r'^untrusted-[0-9a-f]{32}$','untrusted-NONCE',e.tag),
                        attrs={k:v for k,v in e.attrib.items() if k!='nonce'},
                        text=(e.text or '').replace(nonce or '\0','NONCE'),
                        children=[element(c) for c in e])
        return element(tree)
    return re.sub(r'\x1b\[[0-9;]*m','',text)


def save_compare(out, label, fmt, a, b):
    prefix=out/label
    ref_file=prefix.with_suffix(f'.reference.{EXT[fmt]}');rust_file=prefix.with_suffix(f'.rust.{EXT[fmt]}')
    ref_file.write_text(a);rust_file.write_text(b)
    aa=signature(fmt,a);bb=signature(fmt,b);delta=differences(aa,bb)
    path=prefix.with_suffix(f'.{fmt}.differences.json');path.write_text(json.dumps(delta,indent=2)+'\n')
    return dict(format=fmt,referenceBytes=len(a.encode()),rustBytes=len(b.encode()),rawBytesEqual=a==b,
                semanticDifferenceCount=len(delta),semanticEqual=not delta,
                differencesFile=str(path.relative_to(out)), referenceFile=str(ref_file.relative_to(out)),rustFile=str(rust_file.relative_to(out)),
                randomNonceExpected=fmt=='llm')


def main():
    parser=argparse.ArgumentParser();parser.add_argument('--reference',type=pathlib.Path,default=ROOT.parent/'reference');parser.add_argument('--binary',type=pathlib.Path,default=ROOT/'target/debug/seo-audit-with-rust');parser.add_argument('--renderer',type=pathlib.Path,default=ROOT/'target/debug/examples/render_report');parser.add_argument('--output',type=pathlib.Path,default=ROOT/'parity-artifacts/reports');parser.add_argument('--scenarios',nargs='+',default=['healthy','broken']);parser.add_argument('--strict',action='store_true');args=parser.parse_args()
    ref=args.reference.resolve();binary=args.binary.resolve();renderer=args.renderer.resolve();out=args.output.resolve();out.mkdir(parents=True,exist_ok=True)
    commit=subprocess.check_output(['git','rev-parse','HEAD'],cwd=ref,text=True).strip();expected=(ROOT/'reference/COMMIT').read_text().strip()
    if commit!=expected:raise RuntimeError(f'Reference commit {commit} differs from pin {expected}')
    env=dict(os.environ,FORCE_COLOR='0',NO_COLOR='1',TZ='UTC')
    command(['node',ROOT/'scripts/reference_renderers.mjs',ref],ROOT,env)
    if not renderer.is_file():
        command([str(pathlib.Path.home()/'.cargo/bin/cargo'),'build','--example','render_report'],ROOT,env,timeout=600)
    with socket.socket() as sock:sock.bind(('127.0.0.1',0));port=sock.getsockname()[1]
    site=subprocess.Popen([sys.executable,str(ROOT/'tests/fixtures/sites.py'),'--port',str(port)],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
    summary=[]
    try:
        for attempt in range(100):
            try:urllib.request.urlopen(f'http://127.0.0.1:{port}/healthy',timeout=1).close();break
            except OSError:
                if site.poll() is not None:raise RuntimeError(site.stderr.read().decode())
                time.sleep(.05)
        else:raise RuntimeError('Controlled test site failed to start')
        with tempfile.TemporaryDirectory(prefix='seo-report-parity-') as home:
            env.update(SEO_AUDIT_HOME=str(pathlib.Path(home)/'rust'),SEOMATOR_HOME=str(pathlib.Path(home)/'reference'))
            for scenario in args.scenarios:
                url=f'http://127.0.0.1:{port}/{scenario}';record=dict(scenario=scenario,url=url,cliFormats=[],sharedInputFormats=[])
                for fmt in FORMATS:
                    ref_path=out/f'{scenario}.cli.reference.{EXT[fmt]}';rust_path=out/f'{scenario}.cli.rust.{EXT[fmt]}'
                    flags=['audit',url,'--no-cwv','--no-save','--timeout','1000','--format',fmt]
                    ref_run=command(['node',ref/'dist/cli.js',*flags,*(['-o',ref_path] if fmt!='console' else [])],ref,env,allowed=(0,1))
                    rust_run=command([binary,*flags,*(['-o',rust_path] if fmt!='console' else [])],ROOT,env,allowed=(0,1))
                    a=ref_path.read_text() if fmt!='console' else ref_run.stdout
                    b=rust_path.read_text() if fmt!='console' else rust_run.stdout
                    compared=save_compare(out,f'{scenario}.cli.{fmt}',fmt,a,b)
                    compared.update(referenceExit=ref_run.returncode,rustExit=rust_run.returncode)
                    (out/f'{scenario}.cli.{fmt}.reference.stderr.txt').write_text(ref_run.stderr)
                    (out/f'{scenario}.cli.{fmt}.rust.stderr.txt').write_text(rust_run.stderr)
                    record['cliFormats'].append(compared)
                    if fmt=='json':shared_input=ref_path
                for fmt in FORMATS:
                    a=command(['node',ref/'dist/parity-renderer.mjs',shared_input,fmt],ref,env).stdout
                    b=command([renderer,shared_input,fmt],ROOT,env).stdout
                    record['sharedInputFormats'].append(save_compare(out,f'{scenario}.shared-input.{fmt}',fmt,a,b))
                summary.append(record)
                print(json.dumps(record),flush=True)
        result=dict(referenceCommit=commit,scenarios=summary,
                    remainingCliDifferences=sum(x['semanticDifferenceCount'] for s in summary for x in s['cliFormats']),
                    remainingRendererDifferences=sum(x['semanticDifferenceCount'] for s in summary for x in s['sharedInputFormats']),
                    comparisonNotes=['All raw outputs and differing field values retained.','LLM nonce is the sole normalized value in structural comparison; original random nonces retained in raw XML.','HTML comparison covers named score/queue text, card messages/names/descriptions/fixes/page scope, page filters, categories, headings, fonts and footer; raw HTML/CSS/layout bytes remain available for review.','Console comparison covers header, health score and finding IDs; full raw output retained for manual layout review.'])
        (out/'summary.json').write_text(json.dumps(result,indent=2)+'\n')
        return 1 if args.strict and (result['remainingCliDifferences'] or result['remainingRendererDifferences']) else 0
    finally:
        site.terminate();site.wait(timeout=10)

if __name__=='__main__':sys.exit(main())
