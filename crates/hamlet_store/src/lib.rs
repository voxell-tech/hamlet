//! The realm's database: its schema, opening it, transactions, the
//! markers of requests done once, and the jobs kept with changes.

pub mod functions;
pub mod ids;
pub mod job;
pub mod marker;
pub mod schema;
#[cfg(test)]
mod tests;

use std::ops::{Deref, DerefMut};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use diesel::connection::{
    AnsiTransactionManager, Connection, SimpleConnection,
    TransactionManager,
};
use diesel::dsl::sql;
use diesel::prelude::*;
use diesel::sql_types::BigInt;
use hamlet_protocol::Version;

/// The connection every query of the realm goes through.
pub type Db = SqliteConnection;

/// The schema's version, in semver. A database of a version it is not
/// compatible with is refused.
const VERSION: Version = Version::new(0, 1, 0);

/// The `application_id` that marks a realm's database.
const APPLICATION: i64 = 1_212_239_181;

const SCHEMA: &str = include_str!("schema.sql");

/// The columns added to the schema since its first release, as table,
/// column and type. A database made without one gains it as it opens.
const ADDED: [(&str, &str, &str); 4] = [
    (
        "tool_call",
        "resolved",
        "TEXT CHECK (resolved IS NULL OR json_valid(resolved))",
    ),
    (
        "wait",
        "overview",
        "TEXT CHECK (overview IS NULL OR json_valid(overview))",
    ),
    ("wait", "by_agent", "INTEGER REFERENCES agent(id)"),
    (
        "hand",
        "access",
        "TEXT NOT NULL DEFAULT 'auto' CHECK (access IN \
         ('supervised', 'accept-edits', 'auto', 'full'))",
    ),
];

/// An enum kept in the database, and written in JSON, as its
/// variant's name in kebab-case.
#[macro_export]
macro_rules! named_text {
    ($(#[$meta:meta])* $vis:vis enum $type:ident { $($body:tt)* }) => {
        #[derive(
            Clone,
            Copy,
            Debug,
            PartialEq,
            Eq,
            Hash,
            ::serde::Serialize,
            ::serde::Deserialize,
            ::diesel::expression::AsExpression,
            ::diesel::deserialize::FromSqlRow,
            ::strum::IntoStaticStr,
            ::strum::EnumString,
            ::strum::Display,
        )]
        #[serde(rename_all = "kebab-case")]
        #[strum(serialize_all = "kebab-case")]
        #[diesel(sql_type = ::diesel::sql_types::Text)]
        $(#[$meta])*
        $vis enum $type { $($body)* }

        impl
            ::diesel::serialize::ToSql<
                ::diesel::sql_types::Text,
                ::diesel::sqlite::Sqlite,
            > for $type
        {
            fn to_sql<'b>(
                &'b self,
                out: &mut ::diesel::serialize::Output<
                    'b,
                    '_,
                    ::diesel::sqlite::Sqlite,
                >,
            ) -> ::diesel::serialize::Result {
                out.set_value(<&'static str>::from(self));
                Ok(::diesel::serialize::IsNull::No)
            }
        }

        impl
            ::diesel::deserialize::FromSql<
                ::diesel::sql_types::Text,
                ::diesel::sqlite::Sqlite,
            > for $type
        {
            fn from_sql(
                value: ::diesel::sqlite::SqliteValue<'_, '_, '_>,
            ) -> ::diesel::deserialize::Result<Self> {
                let name =
                    <String as ::diesel::deserialize::FromSql<
                        ::diesel::sql_types::Text,
                        ::diesel::sqlite::Sqlite,
                    >>::from_sql(value)?;
                name.parse::<Self>().map_err(|_| {
                    format!("not a {}: {name:?}", stringify!($type))
                        .into()
                })
            }
        }
    };
}

/// A realm's database, open in this process alone.
pub struct Store {
    db: Db,
}

impl Store {
    /// Makes the database of a new realm at `path`, which must not
    /// exist, holding the realm's identity `realm`.
    pub fn create(path: &Path, realm: &str, at: i64) -> Result<Self> {
        ensure!(
            !path.try_exists()?,
            "{} already exists",
            path.display()
        );
        let mut db = connect(path)?;
        let mut tx = Tx::begin(&mut db, "BEGIN IMMEDIATE")?;
        tx.batch_execute(SCHEMA)?;
        diesel::insert_into(schema::realm::table)
            .values((
                schema::realm::id.eq(1),
                schema::realm::identity.eq(realm),
                schema::realm::version.eq(VERSION.to_string()),
                schema::realm::made.eq(at),
            ))
            .execute(&mut *tx)?;
        tx.batch_execute(&format!(
            "PRAGMA application_id = {APPLICATION};"
        ))?;
        tx.commit().with_context(|| {
            format!("creating {}", path.display())
        })?;
        Self::ready(db)
    }

    /// Opens the database at `path`, refusing one that is missing or
    /// not a realm's of this schema's version.
    pub fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.try_exists()?,
            "the realm's database {} is missing",
            path.display()
        );
        let mut db = connect(path)?;
        check(&mut db)
            .and_then(|()| add_columns(&mut db))
            .and_then(|()| grants_by_actor(&mut db))
            .and_then(|()| drop_tool_switches(&mut db))
            .and_then(|()| drop_channels(&mut db))
            .and_then(|()| add_watches(&mut db))
            .and_then(|()| add_devices(&mut db))
            .with_context(|| format!("opening {}", path.display()))?;
        Self::ready(db)
    }

    fn ready(mut db: Db) -> Result<Self> {
        // A reply goes out after its commit, so the commit must be on
        // disk by then.
        db.batch_execute(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;",
        )?;
        Ok(Self { db })
    }

    /// The realm's identity, as its folder's realm.id holds it too.
    pub fn realm_id(&mut self) -> Result<String> {
        Ok(schema::realm::table
            .select(schema::realm::identity)
            .get_result(&mut self.db)?)
    }

    /// The open database, for reads outside a transaction.
    pub fn connection(&mut self) -> &mut Db {
        &mut self.db
    }

    /// A transaction that takes the write lock at its first write.
    pub fn transaction(&mut self) -> QueryResult<Tx<'_>> {
        Tx::begin(&mut self.db, "BEGIN")
    }

    /// A transaction that holds the write lock from its start.
    pub fn immediate(&mut self) -> QueryResult<Tx<'_>> {
        Tx::begin(&mut self.db, "BEGIN IMMEDIATE")
    }
}

/// Begins a transaction on `db` that holds the write lock from its
/// start, unless one is open already. It stays open until [`commit`]
/// or [`unwind`].
pub fn begin(db: &mut Db) -> Result<()> {
    let open =
        AnsiTransactionManager::transaction_manager_status_mut(db)
            .transaction_depth()?;
    if open.is_none() {
        AnsiTransactionManager::begin_transaction_sql(
            db,
            "BEGIN IMMEDIATE",
        )?;
    }
    Ok(())
}

/// Commits the transaction [`begin`] opened on `db`, if one is open.
/// A savepoint still open inside it is a defect.
pub fn commit(db: &mut Db) -> Result<()> {
    let open =
        AnsiTransactionManager::transaction_manager_status_mut(db)
            .transaction_depth()?;
    match open.map(std::num::NonZeroU32::get) {
        None => Ok(()),
        Some(1) => {
            Ok(AnsiTransactionManager::commit_transaction(db)?)
        }
        Some(depth) => anyhow::bail!(
            "a transaction to commit holds {} savepoints still open",
            depth - 1
        ),
    }
}

/// Rolls back every transaction and savepoint `db` has open, as a
/// panic inside one leaves them. An error means the connection
/// cannot say or cannot roll back, and must be opened again.
pub fn unwind(db: &mut Db) -> Result<()> {
    loop {
        let open =
            AnsiTransactionManager::transaction_manager_status_mut(
                db,
            )
            .transaction_depth()?;
        if open.is_none() {
            return Ok(());
        }
        AnsiTransactionManager::rollback_transaction(db)?;
    }
}

/// A transaction on the store, rolled back when dropped uncommitted.
pub struct Tx<'a> {
    db: &'a mut Db,
    open: bool,
}

impl<'a> Tx<'a> {
    fn begin(db: &'a mut Db, sql: &str) -> QueryResult<Self> {
        AnsiTransactionManager::begin_transaction_sql(db, sql)?;
        Ok(Self { db, open: true })
    }

    pub fn commit(mut self) -> QueryResult<()> {
        self.open = false;
        AnsiTransactionManager::commit_transaction(self.db)
    }

    /// Ends the transaction leaving nothing of it, with the error a
    /// drop cannot return.
    pub fn rollback(mut self) -> QueryResult<()> {
        self.open = false;
        AnsiTransactionManager::rollback_transaction(self.db)
    }
}

impl Deref for Tx<'_> {
    type Target = Db;

    fn deref(&self) -> &Db {
        self.db
    }
}

impl DerefMut for Tx<'_> {
    fn deref_mut(&mut self) -> &mut Db {
        self.db
    }
}

impl Drop for Tx<'_> {
    fn drop(&mut self) {
        if self.open {
            let _ =
                AnsiTransactionManager::rollback_transaction(self.db);
        }
    }
}

fn connect(path: &Path) -> Result<Db> {
    let url =
        path.to_str().context("the database's path is not UTF-8")?;
    let mut db = Db::establish(url)
        .with_context(|| format!("opening {}", path.display()))?;
    db.batch_execute("PRAGMA busy_timeout = 5000;")?;
    Ok(db)
}

/// Adds each of [`ADDED`] that `db` was made without.
fn add_columns(db: &mut Db) -> Result<()> {
    if missing(db)?.is_empty() {
        return Ok(());
    }
    let mut tx = Tx::begin(db, "BEGIN IMMEDIATE")?;
    // Another process may have added them since.
    for (table, column, kind) in missing(&mut tx)? {
        tx.batch_execute(&format!(
            "ALTER TABLE {table} ADD COLUMN {column} {kind};"
        ))?;
    }
    Ok(tx.commit()?)
}

/// The columns of [`ADDED`] that `db` has not.
fn missing(
    db: &mut Db,
) -> Result<Vec<(&'static str, &'static str, &'static str)>> {
    let mut missing = Vec::new();
    for added @ (table, column, _) in ADDED {
        let found = diesel::select(sql::<BigInt>(&format!(
            "(SELECT count(*) FROM pragma_table_info('{table}') \
             WHERE name = '{column}')"
        )))
        .get_result::<i64>(db)?;
        if found == 0 {
            missing.push(added);
        }
    }
    Ok(missing)
}

/// Drops the table of tools a parent turned off, which an older realm
/// has: no agent's tools are turned off now.
fn drop_tool_switches(db: &mut Db) -> Result<()> {
    db.batch_execute("DROP TABLE IF EXISTS agent_tool_off;")?;
    Ok(())
}

/// Rebuilds the session grants so they keep the actor that gave them,
/// a chief or a parent. An older realm's rows are kept as their
/// chief's; a server from before this cannot read them afterwards.
fn grants_by_actor(db: &mut Db) -> Result<()> {
    let old = diesel::select(sql::<BigInt>(
        "(SELECT count(*) FROM pragma_table_info('session_grant') \
         WHERE name = 'chief')",
    ))
    .get_result::<i64>(db)?;
    if old == 0 {
        return Ok(());
    }
    let mut tx = Tx::begin(db, "BEGIN IMMEDIATE")?;
    tx.batch_execute(
        "ALTER TABLE session_grant RENAME TO session_grant_chief;
         ALTER TABLE session_tool_grant RENAME TO \
         session_tool_grant_chief;
         CREATE TABLE session_grant (
             conversation INTEGER NOT NULL REFERENCES \
         conversation(id),
             by TEXT NOT NULL,
             edit INTEGER NOT NULL DEFAULT 0 CHECK (edit IN (0, 1)),
             command INTEGER NOT NULL DEFAULT 0 CHECK (command IN \
         (0, 1)),
             PRIMARY KEY (conversation, by)
         ) STRICT, WITHOUT ROWID;
         CREATE TABLE session_tool_grant (
             conversation INTEGER NOT NULL REFERENCES \
         conversation(id),
             by TEXT NOT NULL,
             tool TEXT NOT NULL,
             PRIMARY KEY (conversation, by, tool)
         ) STRICT, WITHOUT ROWID;
         INSERT INTO session_grant (conversation, by, edit, command)
             SELECT conversation, 'chief:' || chief, edit, command
             FROM session_grant_chief;
         INSERT INTO session_tool_grant (conversation, by, tool)
             SELECT conversation, 'chief:' || chief, tool
             FROM session_tool_grant_chief;
         DROP TABLE session_grant_chief;
         DROP TABLE session_tool_grant_chief;",
    )?;
    tx.commit()?;
    Ok(())
}

/// Removes from an older realm's database what the schema no longer
/// holds, once: the channels, their agreements and charges, which
/// no agent needs to send a message. A server from before this
/// cannot read the database afterwards.
fn drop_channels(db: &mut Db) -> Result<()> {
    let old = diesel::select(sql::<BigInt>(
        "(SELECT count(*) FROM sqlite_schema WHERE type = 'table' \
         AND name = 'channel_charge')",
    ))
    .get_result::<i64>(db)?;
    if old == 0 {
        return Ok(());
    }
    let mut tx = Tx::begin(db, "BEGIN IMMEDIATE")?;
    tx.batch_execute(
        "ALTER TABLE budget_reset DROP COLUMN channel_charge;
         DROP TABLE channel_charge;
         DROP TABLE agreement;
         DROP TABLE channel;",
    )?;
    tx.commit()?;
    Ok(())
}

/// The statements of the schema that make the `watch` table.
fn watch_statements() -> &'static str {
    let from = SCHEMA
        .find("CREATE TABLE watch (")
        .expect("the schema makes the watch table");
    let last = "CREATE INDEX watch_agent ON watch(agent, id);";
    let to = SCHEMA[from..]
        .find(last)
        .expect("the schema indexes the watch table")
        + last.len();
    &SCHEMA[from..from + to]
}

/// Gives an older realm's database the `watch` table, and lets its
/// `input.kind` and `task.origin` hold `watch`, once. The checks are
/// part of each table's stored definition, so they are edited there.
fn add_watches(db: &mut Db) -> Result<()> {
    let count = |db: &mut Db, query: &str| {
        diesel::select(sql::<BigInt>(query)).get_result::<i64>(db)
    };
    let has_table = count(
        db,
        "(SELECT count(*) FROM sqlite_schema WHERE type = 'table' \
         AND name = 'watch')",
    )? == 1;
    let narrow = count(
        db,
        "(SELECT count(*) FROM sqlite_schema WHERE type = 'table' \
         AND name IN ('input', 'task') AND sql NOT LIKE \
         '%''watch''%')",
    )?;
    if has_table && narrow == 0 {
        return Ok(());
    }
    let mut tx = Tx::begin(db, "BEGIN IMMEDIATE")?;
    if !has_table {
        tx.batch_execute(watch_statements())?;
    }
    if narrow > 0 {
        let version = count(
            &mut tx,
            "(SELECT schema_version FROM pragma_schema_version())",
        )?;
        tx.batch_execute(&format!(
            "PRAGMA writable_schema = ON;
             UPDATE sqlite_schema
                SET sql = replace(sql, '''merged'')', '''merged'', \
             ''watch'')')
              WHERE type = 'table' AND name = 'input'
                AND sql NOT LIKE '%''watch''%';
             UPDATE sqlite_schema
                SET sql = replace(sql, '''notice'')', '''notice'', \
             ''watch'')')
              WHERE type = 'table' AND name = 'task'
                AND sql NOT LIKE '%''watch''%';
             PRAGMA schema_version = {};
             PRAGMA writable_schema = OFF;",
            version + 1
        ))?;
    }
    tx.commit()?;
    Ok(())
}

/// Gives an older realm's database the `device` table and its
/// indexes, once.
fn add_devices(db: &mut Db) -> Result<()> {
    let has = diesel::select(sql::<BigInt>(
        "(SELECT count(*) FROM sqlite_schema WHERE type = 'table' \
         AND name = 'device')",
    ))
    .get_result::<i64>(db)?
        == 1;
    if has {
        return Ok(());
    }
    let from = SCHEMA
        .find("CREATE TABLE device (")
        .expect("the schema makes the device table");
    let mut tx = Tx::begin(db, "BEGIN IMMEDIATE")?;
    tx.batch_execute(&SCHEMA[from..])?;
    tx.commit()?;
    Ok(())
}

/// Refuses `db` unless it is a realm's database of this schema's
/// version.
fn check(db: &mut Db) -> Result<()> {
    let mut pragma = |name: &str| {
        diesel::select(sql::<BigInt>(&format!(
            "(SELECT {name} FROM pragma_{name}())"
        )))
        .get_result::<i64>(db)
    };
    ensure!(
        pragma("application_id")? == APPLICATION,
        "the database is not a realm's"
    );

    let version = schema::realm::table
        .select(schema::realm::version)
        .get_result::<String>(db)?
        .parse::<Version>()?;
    ensure!(
        VERSION.is_compatible(&version),
        "the realm's database is version {version}; this server \
         reads only versions compatible with {VERSION}"
    );
    Ok(())
}
