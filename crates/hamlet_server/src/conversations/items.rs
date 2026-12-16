//! The entries a conversation's runtime kept, as the server keeps
//! them for clients.

use anyhow::Result;
use diesel::dsl::sql;
use diesel::prelude::*;
use diesel::sql_types::{Bool, Text};
use hamlet_protocol::runtime::{Block, Item, ItemKind};
use hamlet_store::Db;
use hamlet_store::ids::ConversationId;
use hamlet_store::schema::item;

/// Stores `entry` of `conversation`, once. Returns whether it is new.
pub(crate) fn keep(
    db: &mut Db,
    conversation: ConversationId,
    entry: &Item,
) -> Result<bool> {
    let ordinal = item::table
        .filter(item::conversation.eq(conversation))
        .select(diesel::dsl::max(item::ordinal))
        .first::<Option<i64>>(db)?
        .map_or(0, |last| last + 1);
    let kept = diesel::insert_into(item::table)
        .values((
            item::conversation.eq(conversation),
            item::entry.eq(&entry.entry),
            item::ordinal.eq(ordinal),
            item::body.eq(serde_json::to_string(entry)?),
        ))
        .on_conflict_do_nothing()
        .execute(db)?;
    Ok(kept == 1)
}

/// At most `limit` entries of `conversation` before the ordinal
/// `before`, or its latest, oldest first, with their ordinals.
pub(crate) fn page(
    db: &mut Db,
    conversation: ConversationId,
    before: Option<i64>,
    limit: i64,
) -> Result<Vec<(i64, Item)>> {
    let mut query = item::table
        .filter(item::conversation.eq(conversation))
        .order(item::ordinal.desc())
        .limit(limit)
        .select((item::ordinal, item::body))
        .into_boxed();
    if let Some(before) = before {
        query = query.filter(item::ordinal.lt(before));
    }
    let mut rows = query
        .load::<(i64, String)>(db)?
        .into_iter()
        .map(|(ordinal, body)| {
            Ok((ordinal, serde_json::from_str(&body)?))
        })
        .collect::<Result<Vec<_>>>()?;
    rows.reverse();
    Ok(rows)
}

/// The most characters `read_history` answers with.
const HISTORY_MOST: usize = 12_000;

/// The most characters `read_history` shows of one entry.
const ENTRY_MOST: usize = 800;

/// The entries `read_history` reads at once.
const HISTORY_PAGE: i64 = 200;

/// Entry `ordinal`, as `read_history` shows it: its start, or with a
/// `query` the part around the first match in all its words; none for
/// one with no words, or none matching.
fn shown(
    ordinal: i64,
    entry: &Item,
    query: Option<&[char]>,
) -> Option<String> {
    let words = match entry.kind {
        ItemKind::User => entry.text.clone(),
        ItemKind::Assistant => entry
            .blocks
            .iter()
            .flatten()
            .filter_map(|block| match block {
                Block::Text { text } => Some(text.clone()),
                Block::Call { name, .. } => Some(format!("[{name}]")),
                Block::Thinking { .. } => None,
            })
            .collect::<Vec<_>>()
            .join(" "),
        ItemKind::ToolResult => format!(
            "{}: {}",
            entry.tool.as_deref().unwrap_or("tool"),
            entry.text
        ),
        ItemKind::Summary => format!("(summary) {}", entry.text),
        ItemKind::Other => return None,
    };
    let words = words.trim();
    if words.is_empty() {
        return None;
    }
    let who = match entry.kind {
        ItemKind::User => "in",
        ItemKind::Assistant => "you",
        ItemKind::ToolResult => "tool",
        ItemKind::Summary | ItemKind::Other => "-",
    };
    let chars = words.chars().collect::<Vec<_>>();
    let start = match query {
        Some(query) => {
            let at = folded(words)
                .windows(query.len())
                .position(|window| window == query)?;
            at.saturating_sub(ENTRY_MOST / 4)
        }
        None => 0,
    };
    let end = chars.len().min(start + ENTRY_MOST);
    let mut cut = String::new();
    if start > 0 {
        cut.push_str("[cut] ");
    }
    cut.extend(&chars[start..end]);
    if end < chars.len() {
        cut.push_str(" [cut]");
    }
    Some(format!("#{ordinal} {who}: {cut}"))
}

/// `words` in lower case, a character for each of theirs, so a
/// match's place in it is its place in them.
fn folded(words: &str) -> Vec<char> {
    words
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

/// `conversation`'s entries for `read_history`, oldest first: those
/// matching `query`, else those before `before`, else those before
/// its latest summary, the part it summarised.
pub(crate) fn history(
    db: &mut Db,
    conversation: ConversationId,
    query: Option<&str>,
    before: Option<i64>,
) -> Result<String> {
    let query = query
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(folded);
    let mut before = match (before, &query) {
        (Some(before), _) => Some(before),
        (None, Some(_)) => None,
        (None, None) => latest_summary(db, conversation)?,
    };
    let mut lines = Vec::new();
    let mut size = 0;
    'pages: loop {
        let rows = page(db, conversation, before, HISTORY_PAGE)?;
        let Some(&(first, _)) = rows.first() else {
            break;
        };
        for (ordinal, entry) in rows.iter().rev() {
            let Some(line) = shown(*ordinal, entry, query.as_deref())
            else {
                continue;
            };
            size += line.len() + 1;
            if size > HISTORY_MOST && !lines.is_empty() {
                break 'pages;
            }
            lines.push(line);
        }
        // Paging reads one page that shows something; a search reads
        // on to the start.
        if query.is_none() && !lines.is_empty() {
            break;
        }
        before = Some(first);
    }
    if lines.is_empty() {
        return Ok(match query {
            Some(_) => "Nothing earlier matches.".into(),
            None => "There is nothing earlier.".into(),
        });
    }
    lines.reverse();
    Ok(format!(
        "{}\n\nEach line is #number, then who: in for what you were \
         given, you for your answers, tool for results. Read \
         further back with `before`: the first number here.",
        lines.join("\n")
    ))
}

/// The ordinal of `conversation`'s latest summary, if it has one.
fn latest_summary(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<Option<i64>> {
    Ok(item::table
        .filter(item::conversation.eq(conversation))
        .filter(sql::<Bool>(
            "json_extract(body, '$.kind') = 'summary'",
        ))
        .select(diesel::dsl::max(item::ordinal))
        .first::<Option<i64>>(db)?)
}

/// The last words the assistant answered the input `request` of
/// `conversation` with, before the next input.
pub(crate) fn answer_of(
    db: &mut Db,
    conversation: ConversationId,
    request: &str,
) -> Result<Option<String>> {
    let start = item::table
        .filter(item::conversation.eq(conversation))
        .filter(
            sql::<Bool>("json_extract(body, '$.request') = ")
                .bind::<Text, _>(request),
        )
        .select(item::ordinal)
        .first::<i64>(db)
        .optional()?;
    let Some(start) = start else {
        return Ok(None);
    };
    let bodies = item::table
        .filter(item::conversation.eq(conversation))
        .filter(item::ordinal.gt(start))
        .order(item::ordinal)
        .select(item::body)
        .load::<String>(db)?;
    let mut answer = None;
    for body in bodies {
        let entry = serde_json::from_str::<Item>(&body)?;
        match entry.kind {
            ItemKind::User if entry.request.is_some() => break,
            ItemKind::Assistant => {
                let text = entry
                    .blocks
                    .iter()
                    .flatten()
                    .filter_map(|block| match block {
                        Block::Text { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                if !text.trim().is_empty() {
                    answer = Some(text.trim().to_owned());
                }
            }
            _ => {}
        }
    }
    Ok(answer)
}

/// The last entry of `conversation`.
pub(crate) fn last(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<Option<Item>> {
    Ok(page(db, conversation, None, 1)?.pop().map(|(_, item)| item))
}
