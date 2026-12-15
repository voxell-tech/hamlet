---
status: accepted
---

# The server queries its store through Diesel

The server reaches `realm.sqlite` through Diesel's SQLite backend, on the
connections `hamlet_store` opens. Each query is written in Diesel's query
builder against `schema.rs`, which `cargo test -p hamlet_store` generates
from `schema.sql` and rewrites when it is stale. The schema is that one
SQL file, created in one transaction for a new store, and a store of an
incompatible version is refused (ADR 0013).

A store made before a change opens as it is brought up to date, with no
migration table: a column added to the schema is added to an older store
(`ADDED` in `hamlet_store`), and what the schema dropped is dropped from
it, once, as the channels' tables were when channels went. A server from
before such a step cannot read the store afterwards.

## Considered options

- rusqlite with SQL in strings. No column or type is checked until the
  statement runs.
- Diesel's migrations. They keep a table of their own and upgrade an older
  store, where the store has one version and refuses the others.
- SQLx. Its checked queries need a database or a cache of every query at
  build time, and its API is async where the server's store is not.

## Consequences

- A query that names a missing column, compares unlike types or reads a
  row into the wrong shape does not compile.
- What the query builder cannot say stays SQL in a `diesel::dsl::sql`
  fragment: SQLite's JSON functions and `date`.
- SQLite is bundled through `libsqlite3-sys`.
- Every query takes `&mut SqliteConnection`, so a read needs mutable
  access to the store.
- A store path must be UTF-8, as Diesel opens a database by URL.
- Closing the store cannot return an error: Diesel closes the connection
  when it drops, and panics if SQLite refuses.
