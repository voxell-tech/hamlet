//! The tools that read the web without a window: `web_search` and
//! `web_fetch`. The server makes the request itself, so they work
//! for every agent, workers included (ADR 0017).

use std::sync::LazyLock;
use std::time::Duration;

use hamlet_protocol::client::{is_on_this_machine, web_address};
use regex::Regex;
use url::Url;

/// The most results a search shows.
const RESULTS_MOST: usize = 10;

/// The most bytes of a page fetched.
const BODY_MOST: usize = 2 * 1024 * 1024;

/// How long a request may take.
const WITHIN: Duration = Duration::from_secs(30);

const AGENT: &str = "Mozilla/5.0 (compatible; Hamlet)";

/// The address of the search page that answers `query`.
const SEARCH: &str = "https://html.duckduckgo.com/html/";

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(AGENT)
        .timeout(WITHIN)
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 8 {
                attempt.error("too many redirects")
            } else if is_on_this_machine(attempt.url().as_str()) {
                attempt.error("redirected to this machine")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .map_err(|error| format!("No client: {error}."))
}

/// The body of the page at `url`, cut at [`BODY_MOST`], and whether
/// it is HTML.
async fn get(url: &Url) -> Result<(String, bool), String> {
    let mut response =
        client()?.get(url.clone()).send().await.map_err(|error| {
            format!("The request failed: {error}.")
        })?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("The page answered {status}."));
    }
    let html = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|kind| {
            kind.contains("html") || kind.contains("xml")
        });
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| format!("The request failed: {error}."))?
    {
        body.extend_from_slice(&chunk);
        if body.len() >= BODY_MOST {
            body.truncate(BODY_MOST);
            break;
        }
    }
    Ok((String::from_utf8_lossy(&body).into_owned(), html))
}

/// The page at the address `typed`, as text.
pub(super) async fn fetch(typed: &str) -> Result<String, String> {
    let address = web_address(typed)
        .ok_or_else(|| format!("`{typed}` is not an address."))?;
    let url = Url::parse(&address)
        .map_err(|_| format!("`{typed}` is not an address."))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(
            "Only http and https pages can be fetched.".into()
        );
    }
    if is_on_this_machine(url.as_str()) {
        return Err("A page on this machine is not fetched: use \
                    web_open, or a shell command."
            .into());
    }
    let (body, html) = get(&url).await?;
    Ok(if html { text_of(&body) } else { body })
}

/// A search engine the tools can ask, so another can take the place
/// of the one in use.
trait Engine {
    /// The address that answers `query`.
    fn address(&self, query: &str) -> Result<Url, String>;

    /// The results the page lists, as title, address and snippet.
    fn results(&self, page: &str) -> Vec<String>;
}

/// DuckDuckGo's page of results without scripts, which needs no key.
struct DuckDuckGo;

impl Engine for DuckDuckGo {
    fn address(&self, query: &str) -> Result<Url, String> {
        let mut url =
            Url::parse(SEARCH).map_err(|error| error.to_string())?;
        url.query_pairs_mut().append_pair("q", query);
        Ok(url)
    }

    fn results(&self, page: &str) -> Vec<String> {
        results_of(page)
    }
}

/// The results of searching the web for `query`.
pub(super) async fn search(query: &str) -> Result<String, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("Give the words to search for.".into());
    }
    let engine = DuckDuckGo;
    let (body, _) = get(&engine.address(query)?).await?;
    let results = engine.results(&body);
    if results.is_empty() {
        return Ok("No results.".into());
    }
    Ok(results.join("\n\n"))
}

static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?s)<a[^>]*class="result__a"[^>]*href="([^"]*)"[^>]*>(.*?)</a>"#,
    )
    .expect("a valid pattern")
});

static SNIPPET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<a[^>]*class="result__snippet"[^>]*>(.*?)</a>"#)
        .expect("a valid pattern")
});

/// The results a search page lists, as title, address and snippet.
fn results_of(page: &str) -> Vec<String> {
    let snippets = SNIPPET
        .captures_iter(page)
        .map(|found| strip(&found[1]))
        .collect::<Vec<_>>();
    LINK.captures_iter(page)
        .enumerate()
        .filter_map(|(at, found)| {
            let address = target_of(&found[1])?;
            let title = strip(&found[2]);
            let snippet =
                snippets.get(at).cloned().unwrap_or_default();
            Some(format!("{title}\n{address}\n{snippet}"))
        })
        .take(RESULTS_MOST)
        .collect()
}

/// The address a result's link leads to, unwrapped from the search
/// engine's redirect.
fn target_of(href: &str) -> Option<String> {
    let href = decode(href);
    let full = if href.starts_with("//") {
        format!("https:{href}")
    } else {
        href
    };
    let url = Url::parse(&full).ok()?;
    let target = url
        .query_pairs()
        .find(|(key, _)| key == "uddg")
        .map(|(_, value)| value.into_owned());
    match target {
        Some(target) => Some(target),
        None if url.host_str() == Some("duckduckgo.com") => None,
        None => Some(full),
    }
}

static SCRIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<(script|style|noscript|svg|head)\b.*?</(script|style|noscript|svg|head)>|<!--.*?-->",
    )
    .expect("a valid pattern")
});

static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)</?(p|div|br|li|ul|ol|tr|table|h[1-6]|section|article|header|footer|pre|blockquote)\b[^>]*>",
    )
    .expect("a valid pattern")
});

static TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<[^>]*>").expect("a valid pattern")
});

/// The text of HTML `page`, a line to each block.
fn text_of(page: &str) -> String {
    let page = SCRIPT.replace_all(page, " ");
    let page = BLOCK.replace_all(&page, "\n");
    let page = TAG.replace_all(&page, "");
    let page = decode(&page);
    let mut lines = Vec::new();
    for line in page.lines() {
        let line =
            line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// `html` without its tags, on one line.
fn strip(html: &str) -> String {
    let text = TAG.replace_all(html, "");
    decode(&text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` with the common character references read.
fn decode(text: &str) -> String {
    text.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_read_as_its_text() {
        let page = "<html><head><title>t</title></\
                    head><body><script>var a;</script><h1>Hi &amp; \
                    bye</h1><p>One \
                    <b>two</b></p><p>Three</p></body></html>";
        assert_eq!(text_of(page), "Hi & bye\nOne two\nThree");
    }

    #[test]
    fn a_result_leads_to_the_address_behind_the_redirect() {
        let page = r#"<a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa&amp;rut=x">An <b>example</b></a>
            <a class="result__snippet" href="x">About it</a>"#;
        assert_eq!(
            results_of(page),
            vec!["An example\nhttps://example.com/a\nAbout it"]
        );
    }
}
