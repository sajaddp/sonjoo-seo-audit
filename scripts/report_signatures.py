"""Compare recorded reports by content and structure."""
import html
import json
import re
import xml.etree.ElementTree as ET
from html.parser import HTMLParser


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
