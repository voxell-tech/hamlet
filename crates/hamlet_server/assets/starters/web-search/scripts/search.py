#!/usr/bin/env python3
"""Search the web and print the top results as plain text.

DuckDuckGo's text-only page is asked first, as a text browser asks it: it
answers scripts that its other pages meet with a captcha. Bing, then
Wikipedia, are asked when it gives nothing. Results that share no word with
the query are dropped, since an engine that suspects a script often answers
with unrelated pages rather than an error.

Usage: search.py "query" [max_results]
"""
import base64
import html
import json
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

TEXT_BROWSER = "Lynx/2.9.0dev.12 libwww-FM/2.14 SSL-MM/1.4.1 OpenSSL/3.0.13"
BROWSER = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36"
# Wikipedia refuses a script that poses as a browser and lets in one that says what it is.
HONEST = "web-search/1.0 (a Hamlet agent skill; Python urllib)"
STOP = set("a an and are as at be by can do does for from how i in is it of on or the this to what when where which who why with you your".split())


def text(fragment):
    return re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", "", fragment))).strip()


def fetch(url, agent, data=None):
    headers = {"User-Agent": agent, "Accept-Language": "en-US,en;q=0.9", "Accept": "text/html,*/*"}
    req = urllib.request.Request(url, data=data, headers=headers)
    with urllib.request.urlopen(req, timeout=15) as resp:
        return resp.read().decode(resp.headers.get_content_charset() or "utf-8", "replace")


def duckduckgo(query, limit):
    page = fetch("https://lite.duckduckgo.com/lite/", TEXT_BROWSER, urllib.parse.urlencode({"q": query, "kl": "wt-wt"}).encode())
    results = []
    rows = re.split(r"class='result-link'", page)
    for i, row in enumerate(rows[1:]):
        head = rows[i][rows[i].rfind("<a "):]
        link = re.search(r'href="([^"]+)"', head)
        title = re.match(r"[^>]*>(.*?)</a>", row, re.S)
        snippet = re.search(r"class='result-snippet'>(.*?)</td>", row, re.S)
        if not link or not title:
            continue
        url = html.unescape(link.group(1))
        if "duckduckgo.com/y.js" in url or "ad_domain" in url:
            continue  # an advert
        results.append((text(title.group(1)), url, text(snippet.group(1)) if snippet else ""))
    if not results and re.search(r"anomaly|captcha|challenge-form", page, re.I):
        raise RuntimeError("asked for a captcha")
    return results


def bing_target(href):
    """Bing wraps links as bing.com/ck/a?...&u=a1<base64 of the target>."""
    href = html.unescape(href)
    found = urllib.parse.parse_qs(urllib.parse.urlparse(href).query).get("u")
    if found and found[0].startswith("a1"):
        code = found[0][2:]
        try:
            return base64.urlsafe_b64decode(code + "=" * (-len(code) % 4)).decode()
        except ValueError:
            pass
    return href


def bing(query, limit):
    params = {"q": query, "setlang": "en", "cc": "US", "mkt": "en-US"}
    page = fetch("https://www.bing.com/search?" + urllib.parse.urlencode(params), BROWSER)
    results = []
    for block in re.findall(r'<li class="b_algo"(.*?)</li>', page, re.S):
        link = re.search(r'<h2[^>]*>\s*<a[^>]*href="([^"]+)"[^>]*>(.*?)</a>', block, re.S)
        snippet = re.search(r"<p[^>]*>(.*?)</p>", block, re.S)
        if link:
            results.append((text(link.group(2)), bing_target(link.group(1)), text(snippet.group(1)) if snippet else ""))
    return results


def wikipedia(query, limit):
    url = "https://en.wikipedia.org/w/api.php?" + urllib.parse.urlencode(
        {"action": "query", "list": "search", "format": "json", "srlimit": min(max(limit * 2, 10), 50), "srsearch": query}
    )
    found = json.loads(fetch(url, HONEST)).get("query", {}).get("search", [])
    return [
        (hit["title"], "https://en.wikipedia.org/wiki/" + urllib.parse.quote(hit["title"].replace(" ", "_")), text(hit.get("snippet", "")))
        for hit in found
    ]


def words(value, loose=False):
    """The words worth matching; loose keeps every word, even "C" or "it"."""
    found = re.findall(r"[a-z0-9]+", value.lower())
    return {w for w in found if loose or (w not in STOP and (len(w) > 1 or w.isdigit()))}


def relevant(query, results):
    """Keep the results that share a word with the query."""
    loose = False
    wanted = words(query)
    if not wanted:  # a query of only short or common words, such as "C++" or "who is it"
        loose, wanted = True, words(query, True)
    if not wanted:
        return results  # symbols only: nothing to compare, so keep what the engine gave
    return [r for r in results if wanted & words(" ".join(r), loose)]


ENGINES = [("DuckDuckGo", duckduckgo), ("Bing", bing), ("Wikipedia only", wikipedia)]


def main():
    if len(sys.argv) < 2 or not sys.argv[1].strip():
        sys.exit('usage: search.py "query" [max_results]')
    query = sys.argv[1]
    try:
        limit = int(sys.argv[2]) if len(sys.argv) > 2 else 8
    except ValueError:
        sys.exit("error: max_results must be a whole number, not %r" % sys.argv[2])
    if limit < 1:
        sys.exit("error: max_results must be at least 1")
    failures = []
    for name, engine in ENGINES:
        try:
            found = engine(query, limit)
        except urllib.error.HTTPError as e:
            failures.append(f"{name}: HTTP {e.code}")
            continue
        except urllib.error.URLError as e:
            failures.append(f"{name}: could not be reached ({getattr(e, 'reason', e)})")
            continue
        except Exception as e:
            failures.append(f"{name}: {e}")
            continue
        results = relevant(query, found)[:limit]
        if not results:
            why = "only unrelated results" if found else "no results"
            failures.append(f"{name}: {why}")
            time.sleep(1)
            continue
        if name != ENGINES[0][0]:
            print(f"[results from {name}; " + "; ".join(failures) + "]")
        for n, (title, url, snippet) in enumerate(results, 1):
            print(f"{n}. {title}\n   {url}")
            if snippet:
                print(f"   {snippet}")
        return
    sys.exit(
        "error: no search engine gave results. " + "; ".join(failures) + ". If none could be reached, tool network access may be off."
    )


if __name__ == "__main__":
    main()
