"""Check static repository documentation without compiling Sonjoo."""

import re
from urllib.parse import unquote, urlsplit

from verify_workflows import ROOT, verify_donation_docs


def main():
    verify_donation_docs()
    failures = []
    pages = [*ROOT.glob("*.md"), *ROOT.glob("docs/*.md"), *ROOT.glob("docs/examples/*.md"),
             *ROOT.glob("docs/releases/*.md")]
    for page in sorted(pages):
        if page.name in {"CRAWL_BENCHMARK.md", "DEVELOPMENT.md", "RULE_VALIDATION.md"}:
            # These pages are also published and validated by the site build.
            continue
        source = re.sub(r"(?ms)^(`{3,}|~{3,})[^\n]*\n.*?^\1[ \t]*(?:\n|$)", "", page.read_text(encoding="utf-8"))
        for link in re.findall(r"\]\((<[^>\n]+>|[^\s()]+)\)", source):
            target = urlsplit(link.strip("<>"))
            if target.scheme or target.netloc or not target.path or target.path.startswith("/"):
                continue
            destination = (page.parent / unquote(target.path)).resolve()
            if not destination.is_relative_to(ROOT) or not destination.exists():
                failures.append(f"{page.relative_to(ROOT)}: missing local target {link!r}")
    if failures:
        raise SystemExit("\n".join(failures))


if __name__ == "__main__":
    main()
