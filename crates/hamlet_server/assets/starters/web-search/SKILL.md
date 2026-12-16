---
name: web-search
description: Search the web and get the top results (title, URL, snippet) as plain text.
usage: python3 -I skills/web-search/scripts/search.py "your query" [max_results]
---

Needs tool network access (a chief turns on "Tools network access" in the settings) and python3.

```sh
python3 -I skills/web-search/scripts/search.py "your query" [max_results]
```

Prints up to `max_results` results (default 8), each as title, URL and snippet.
To read one of the pages, use the `read-webpage` skill with its URL.

It asks DuckDuckGo's text-only page first, as a text browser does, since its
other pages answer scripts with a captcha. When that gives nothing it asks Bing,
then Wikipedia, and says which one answered and why the others did not.

Results that share no word with the query are dropped: an engine that takes
you for a script often answers with unrelated pages instead of an error. If
every engine gives only unrelated pages, it says so and exits 1.

Search engines stop answering after many searches in a row, so put everything
you need into a few good queries rather than many small ones.

If it prints an error, report that error to the user as it is. Do not answer
from memory and present it as a search result.
