#!/usr/bin/env python3
"""Fetch a URL and print its readable text.

Usage: read.py URL [max_chars] [start]
"""
import re
import sys
import urllib.error
import urllib.request
import zlib
from html import unescape
from html.parser import HTMLParser

UA = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36"
# Sites such as Wikipedia refuse a script that poses as a browser and let in one that says what it is.
HONEST_UA = "read-webpage/1.0 (a Hamlet agent skill; Python urllib)"
MAX_BYTES = 4_000_000
SKIP = {"script", "style", "noscript", "svg", "nav", "footer", "form", "iframe", "template", "button", "select"}
BLOCK = {
    "p", "div", "br", "li", "tr", "td", "th", "dt", "dd", "h1", "h2", "h3", "h4", "h5", "h6", "section",
    "article", "main", "aside", "header", "pre", "blockquote", "figure", "figcaption", "table", "ul", "ol", "hr",
}
TEXT_TYPES = {"application/json", "application/xml", "application/javascript", "application/x-javascript"}


class Text(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts, self.skipping, self.title = [], 0, ""
        self.in_head = self.in_body = self.in_title = False

    def handle_starttag(self, tag, attrs):
        if tag == "head":
            self.in_head = True
        elif tag == "body":
            self.in_head, self.in_body = False, True
        if tag in SKIP:
            self.skipping += 1
        elif tag == "title" and not self.in_body and not self.skipping and not self.title:
            self.in_title = True
        elif tag in BLOCK:
            self.parts.append("\n")
        else:
            self.parts.append("\x00")  # an inline boundary: a space unless punctuation follows

    def handle_startendtag(self, tag, attrs):
        if tag in BLOCK:
            self.parts.append("\n")
        elif tag not in SKIP:
            self.parts.append("\x00")

    def handle_endtag(self, tag):
        if tag == "head":
            self.in_head = False
        if tag in SKIP:
            if self.skipping:
                self.skipping -= 1
        elif tag == "title":
            self.in_title = False
        elif tag in BLOCK:
            self.parts.append("\n")
        else:
            self.parts.append("\x00")

    def handle_data(self, data):
        if self.in_title:
            self.title += data
        elif not self.skipping and not self.in_head:
            self.parts.append(data)

    def text(self):
        out = "".join(self.parts)
        out = re.sub(r"\x00+(?=[.,;:!?)\]}%'’”])", "", out)
        out = out.replace("\x00", " ")
        out = re.sub(r"[ \t\r\f\v\u00a0]+", " ", out)
        out = re.sub(r" *\n *", "\n", out)
        return re.sub(r"\n{3,}", "\n\n", out).strip()


def inflate(raw, encoding):
    """Undo gzip or deflate, stopping at MAX_BYTES of output."""
    if encoding in ("gzip", "x-gzip"):
        tries = [16 + zlib.MAX_WBITS]
    elif encoding == "deflate":
        tries = [zlib.MAX_WBITS, -zlib.MAX_WBITS]  # zlib-wrapped, then raw deflate
    else:
        return raw
    error = None
    for bits in tries:
        try:
            return zlib.decompressobj(bits).decompress(raw, MAX_BYTES + 1)
        except zlib.error as e:
            error = e
    raise RuntimeError(f"could not decode the {encoding} response ({error})")


def decode(raw, headers):
    charset = headers.get_content_charset()
    if not charset:
        meta = re.search(rb"""<meta[^>]+charset=["']?([\w-]+)""", raw[:4096], re.I)
        charset = meta.group(1).decode() if meta else "utf-8"
    try:
        return raw.decode(charset, "replace")
    except LookupError:
        return raw.decode("utf-8", "replace")


def fetch(url, agent):
    req = urllib.request.Request(
        url, headers={"User-Agent": agent, "Accept-Language": "en-US,en;q=0.9", "Accept-Encoding": "gzip, deflate"}
    )
    with urllib.request.urlopen(req, timeout=20) as resp:
        raw = inflate(resp.read(MAX_BYTES + 1), (resp.headers.get("Content-Encoding") or "").lower())
        return resp.headers.get_content_type(), raw, resp.headers


def number(value, name):
    try:
        found = int(value)
    except ValueError:
        sys.exit(f"error: {name} must be a whole number, not {value!r}")
    if found < 0:
        sys.exit(f"error: {name} must not be negative")
    return found


def main():
    if len(sys.argv) < 2:
        sys.exit("usage: read.py URL [max_chars] [start]")
    url = sys.argv[1]
    if not re.match(r"https?://", url):
        url = "https://" + url
    limit = number(sys.argv[2], "max_chars") if len(sys.argv) > 2 else 8000
    start = number(sys.argv[3], "start") if len(sys.argv) > 3 else 0
    try:
        try:
            kind, raw, headers = fetch(url, UA)
        except urllib.error.HTTPError as e:
            if e.code not in (403, 429):
                raise
            kind, raw, headers = fetch(url, HONEST_UA)
        cut_short = len(raw) > MAX_BYTES
        body = decode(raw[:MAX_BYTES], headers)
    except urllib.error.HTTPError as e:
        hint = " (the site may block automated readers)" if e.code in (401, 403, 429) else ""
        sys.exit(f"error: the server answered HTTP {e.code} for {url}{hint}")
    except urllib.error.URLError as e:
        sys.exit(f"error: could not reach {url} ({e.reason}). Tool network access may be off.")
    except Exception as e:
        sys.exit(f"error: {e}")

    is_html = "html" in kind or (kind == "text/plain" and re.match(r"\s*<(!doctype|html)", body, re.I))
    if is_html:
        parser = Text()
        parser.feed(body)
        parser.close()
        text, title = parser.text(), re.sub(r"\s+", " ", unescape(parser.title)).strip()
    elif kind in TEXT_TYPES or kind.startswith("text/") or kind.endswith(("+json", "+xml")):
        text, title = body.strip(), ""
    else:
        sys.exit(f"error: {url} is not text (content type {kind}); this skill reads web pages only")

    if title:
        print(f"# {title}\n")
    if not text:
        sys.exit(f"error: no readable text found at {url}; the page may need JavaScript, or blocks automated readers")
    if start >= len(text):
        sys.exit(f"error: start {start} is past the end of the text ({len(text)} characters)")
    print(text[start:start + limit])
    end = start + limit
    if end < len(text):
        print(f"\n[cut at {end} of {len(text)} characters; pass start {end} to read on]")
    if is_html and len(text) < 300 and len(body) > 5000:
        print("\n[little text for a large page: it may need JavaScript to show its content]")
    if cut_short:
        print(f"\n[the page was larger than {MAX_BYTES:,} bytes; only the start was read]")


if __name__ == "__main__":
    main()
