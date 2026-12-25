"""Compare the two Sonjoo projections on the same small offline multilingual crawl."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import urlencode
from urllib.error import HTTPError
from urllib.request import Request, urlopen

import psutil
from sentence_embeddings import load, embed
from verify_workflows import ROOT, port, wait
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# Anchor, paraphrase, unrelated. No labels enter the encoder or the word index.
CASES = [
    ("en", "The train arrived late", "The railway service was delayed", "Fresh bread smells good"),
    ("en", "A child is reading a book", "A young reader enjoys a story", "Our plane landed in Rome"),
    ("fa", "قیمت خانه افزایش یافت", "بهای مسکن بالا رفت", "پرندگان آواز می‌خوانند"),
    ("fa", "امروز هوا سرد است", "دمای هوا امروز پایین است", "کتاب را روی میز گذاشتم"),
]
PAGES = [(lang, text) for lang, *texts in CASES for text in texts]


class Pages(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path not in [f"/{n}" for n in range(len(PAGES))]:
            self.send_error(404)
            return
        lang, text = PAGES[int(self.path[1:])]
        links = ''.join(f'<a href="/{n}" aria-label="Page {n}"></a>' for n in range(1, len(PAGES))) if self.path == '/0' else ''
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.end_headers()
        self.wfile.write(f'<html lang="{lang}"><body><p>{text}</p>{links}</body></html>'.encode())


def word_index(folder):
    # A controlled word baseline using the same model on isolated words.
    model = load()
    words = sorted({word.lower() for _, text in PAGES for word in text.split()})
    with (folder / 'word.vec').open('w', encoding='utf8') as file:
        print(len(words), 384, file=file)
        for word in words:
            print(word, *embed(*model, word)['vector'], file=file)
    subprocess.run([sys.executable, ROOT / 'scripts/index_embeddings.py', folder / 'word.vec',
                    folder / 'word.db', '--languages', 'en,fa'], check=True)


def benchmark(process, base, home, origin):
    wait(base, process)
    token = json.loads((home / 'serve.json').read_text())['token']

    def api(path, body=None):
        request = Request(base + '/api/' + path, data=json.dumps(body).encode() if body else None,
                          headers={'X-Sonjoo-Token': token, 'Content-Type': 'application/json'})
        try:
            with urlopen(request, timeout=60) as response:
                return json.load(response)
        except HTTPError as error:
            raise RuntimeError(error.read().decode()) from error

    run = api('runs', dict(url=origin+'/0', crawl=True, measureCwv=False, maxPages=len(PAGES), categories=['core'],
                          config={'crawler': {'record_text': True}}, save=True))
    for _ in range(600):
        state = api('runs/' + run['runId'])
        if state['status'] != 'running':
            break
        time.sleep(.1)
    assert state['status'] == 'complete', state['status']
    endpoint = 'audits/' + state['auditId'] + '/crawl?'
    server = psutil.Process(process.pid)
    for method in ('word', 'sentence'):
        stop = threading.Event()
        samples = []

        def observe():
            while not stop.is_set():
                try:
                    samples.append(sum(p.memory_info().rss for p in [server, *server.children(recursive=True)]))
                except psutil.NoSuchProcess:
                    pass
                stop.wait(.005)

        thread = threading.Thread(target=observe)
        thread.start()
        try:
            for i, (lang, *_) in enumerate(CASES):
                query = urlencode(dict(view='semantic', embedding=method, reference=f'{origin}/{3*i}'))
                start = time.perf_counter()
                result = api(endpoint + query)
                elapsed = time.perf_counter() - start
                assert result['coverage']['measured'] == len(PAGES)
                scores = {row[0]: row[4] for row in result['rows']}
                print(method, lang, *(scores[f'{origin}/{3*i+j}'] for j in (1, 2)), round(elapsed*1000, 1), 'ms')
        finally:
            stop.set()
            thread.join()
        print(method, 'peak sampled RSS', round(max(samples)/2**20, 1), 'MiB')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(('127.0.0.1', 0), Pages) as fixture:
        folder = Path(tmp)
        word_index(folder)
        threading.Thread(target=fixture.serve_forever, daemon=True).start()
        api_port = port()
        env = dict(os.environ, SONJOO_HOME=tmp, SONJOO_EMBEDDINGS=str(folder/'word.db'),
                   SONJOO_SENTENCE_PYTHON=sys.executable)
        with subprocess.Popen([ROOT/'target/debug/sonjoo', 'serve', '--port', str(api_port), '--no-open'],
                              env=env, stdout=subprocess.DEVNULL) as child:
            try:
                benchmark(child, f'http://127.0.0.1:{api_port}', folder, f'http://127.0.0.1:{fixture.server_port}')
            finally:
                child.terminate()
                fixture.shutdown()
