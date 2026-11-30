//! Every query the server runs.
//!
//! The functions are grouped by the table they own. Two of them deserve a note
//! before you read them:
//!
//! * [`append_log`] serialises itself with an advisory lock. A hash chain is
//!   only a chain if exactly one writer reads the head and appends the next
//!   link; two concurrent publishes that both read the same head would fork it,
//!   and a forked log proves nothing.
//! * [`consume_challenge`] is a single `UPDATE … RETURNING`, not a read
//!   followed by a write. The nonce is the only thing standing between a
//!   captured signature and a replay, so it is spent atomically or not at all.

use chrono::DateTime;
use chrono::Utc;
use sha2::Digest as _;
use sqlx::FromRow as _;
use sqlx::PgPool;
use sqlx::Row as _;

use aevia_registry_core::Error;
use aevia_registry_core::vm::LogEntryView;
use aevia_registry_core::vm::ModuleLink;
use aevia_registry_core::vm::SiteStats;

use crate::models::Challenge;
use crate::models::DeviceCode;
use crate::models::DocsJob;
use crate::models::DocsPage;
use crate::models::GithubOrganisation;
use crate::models::LinkOutcome;
use crate::models::LogEntry;
use crate::models::LogHead;
use crate::models::NewVersion;
use crate::models::Package;
use crate::models::PackageSummary;
use crate::models::Passkey;
use crate::models::ProfileUpdate;
use crate::models::Publisher;
use crate::models::Session;
use crate::models::SigningKey;
use crate::models::Version;
use crate::models::WebAuthnChallenge;
use crate::sql_error;

// ---------------------------------------------------------------- publishers

/// Creates or refreshes a publisher identified by a verified ORCID iD.
///
/// Returns `None` if another provider already owns that registry namespace.
///
/// # Errors
///
/// `E_DB` when the row cannot be written.
pub async fn upsert_orcid_publisher(
    pool: &PgPool,
    handle: &str,
    display_name: Option<&str>,
) -> Result<Option<Publisher>, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot begin the ORCID identity transaction", error))?;
    if let Some(linked) = sqlx::query_as::<_, Publisher>(
        "UPDATE publishers
         SET display_name = COALESCE(publishers.display_name, $2)
         WHERE orcid_id = $1
         RETURNING *",
    )
    .bind(handle)
    .bind(display_name)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot resolve the linked ORCID publisher", error))?
    {
        transaction
            .commit()
            .await
            .map_err(|error| sql_error("cannot finish the ORCID identity transaction", error))?;
        return Ok(Some(linked));
    }
    lock_namespace(&mut transaction, handle).await?;
    let publisher = sqlx::query_as::<_, Publisher>(
        "INSERT INTO publishers (kind, handle, orcid_id, display_name)
         SELECT 'orcid', $1, $1, $2
         WHERE NOT EXISTS (
             SELECT 1 FROM publishers WHERE lower(handle) = lower($1)
         )
         ON CONFLICT (kind, handle) DO UPDATE
            SET display_name = COALESCE(publishers.display_name, EXCLUDED.display_name)
            WHERE publishers.orcid_id = EXCLUDED.orcid_id
         RETURNING *",
    )
    .bind(handle)
    .bind(display_name)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot record the ORCID publisher", error))?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot finish the ORCID identity transaction", error))?;
    Ok(publisher)
}

/// Records a GitHub user by their durable account ID.
///
/// An existing binding keeps its namespace even when the GitHub login changes.
/// Returns `None` if the login cannot be claimed by a new registry identity.
///
/// # Errors
///
/// Returns the database error when the identity cannot be recorded.
pub async fn upsert_github_user(
    pool: &PgPool,
    github_id: i64,
    login: &str,
    display_name: Option<&str>,
    avatar_url: Option<&str>,
) -> Result<Option<Publisher>, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot begin the GitHub identity transaction", error))?;
    let publisher = upsert_github_publisher(
        &mut transaction,
        "github",
        github_id,
        login,
        display_name,
        avatar_url,
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot finish the GitHub identity transaction", error))?;
    Ok(publisher)
}

async fn upsert_github_publisher(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    kind: &str,
    github_id: i64,
    login: &str,
    display_name: Option<&str>,
    avatar_url: Option<&str>,
) -> Result<Option<Publisher>, Error> {
    let normalized_login = login.to_ascii_lowercase();
    let existing = if kind == "github" {
        sqlx::query_as::<_, Publisher>(
            "UPDATE publishers
             SET github_login = $2,
                 display_name = COALESCE(display_name, $3),
                 avatar_url = COALESCE($4, avatar_url)
             WHERE kind IN ('github', 'orcid') AND github_id = $1
             RETURNING *",
        )
        .bind(github_id)
        .bind(&normalized_login)
        .bind(display_name)
        .bind(avatar_url)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot refresh the GitHub publisher", error))?
    } else {
        sqlx::query_as::<_, Publisher>(
            "UPDATE publishers
             SET display_name = COALESCE($3, display_name), avatar_url = COALESCE($4, avatar_url)
             WHERE kind = $1 AND github_id = $2
             RETURNING *",
        )
        .bind(kind)
        .bind(github_id)
        .bind(display_name)
        .bind(avatar_url)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot refresh the GitHub publisher", error))?
    };
    if existing.is_some() {
        return Ok(existing);
    }
    let handle = normalized_login;
    if github_id <= 0
        || !aevia_registry_core::name::valid_github_login(&handle)
        || aevia_registry_core::name::orcid_checksum_ok(&handle)
    {
        return Ok(None);
    }
    lock_namespace(transaction, &handle).await?;
    let stored_login = (kind == "github").then(|| handle.clone());
    let inserted = sqlx::query_as::<_, Publisher>(
        "INSERT INTO publishers (kind, github_id, github_login, handle, display_name, avatar_url)
         SELECT $1, $2, $3, $4, $5, $6
         WHERE NOT EXISTS (SELECT 1 FROM publishers WHERE lower(handle) = $4)
         ON CONFLICT (kind, github_id) DO UPDATE
            SET github_login = COALESCE(EXCLUDED.github_login, publishers.github_login),
                display_name = COALESCE(publishers.display_name, EXCLUDED.display_name),
                avatar_url = COALESCE(EXCLUDED.avatar_url, publishers.avatar_url)
         RETURNING *",
    )
    .bind(kind)
    .bind(github_id)
    .bind(stored_login)
    .bind(handle)
    .bind(display_name)
    .bind(avatar_url)
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| sql_error("cannot record the GitHub publisher", error))?;
    if inserted.is_some() {
        return Ok(inserted);
    }
    // A concurrent sign-in may have reserved this namespace for the same ID.
    sqlx::query_as::<_, Publisher>("SELECT * FROM publishers WHERE kind = $1 AND github_id = $2")
        .bind(kind)
        .bind(github_id)
        .fetch_optional(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot resolve the GitHub account binding", error))
}

async fn lock_namespace(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    handle: &str,
) -> Result<(), Error> {
    // String ownership is claimed once, separately from provider identity.
    sqlx::query("SELECT pg_advisory_xact_lock(71326, hashtext(lower($1)))")
        .bind(handle)
        .execute(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot lock the publisher namespace", error))?;
    Ok(())
}

/// One publisher by id.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn publisher(
    pool: &PgPool,
    id: i64,
) -> Result<Option<Publisher>, Error> {
    sqlx::query_as::<_, Publisher>("SELECT * FROM publishers WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the publisher", error))
}

/// One publisher by handle and kind.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn publisher_by_handle(
    pool: &PgPool,
    kind: &str,
    handle: &str,
) -> Result<Option<Publisher>, Error> {
    sqlx::query_as::<_, Publisher>("SELECT * FROM publishers WHERE kind = $1 AND handle = $2")
        .bind(kind)
        .bind(handle)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the publisher", error))
}

/// A publisher by handle alone, whichever provider it belongs to.
///
/// The order preserves the canonical row if a legacy namespace collides.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn publisher_by_any_handle(
    pool: &PgPool,
    handle: &str,
) -> Result<Option<Publisher>, Error> {
    sqlx::query_as::<_, Publisher>(
        "SELECT * FROM publishers WHERE lower(handle) = lower($1)
         ORDER BY CASE kind WHEN 'github' THEN 0 WHEN 'orcid' THEN 1 ELSE 2 END, id
         LIMIT 1",
    )
    .bind(handle)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot read the publisher", error))
}

/// The newest releases across the registry, for the feed.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn recent_releases(
    pool: &PgPool,
    limit: i64,
) -> Result<Vec<crate::models::Release>, Error> {
    sqlx::query_as::<_, crate::models::Release>(
        "SELECT o.handle AS owner_handle, p.name AS name, v.version AS version,
                p.description AS description, v.checksum AS checksum, v.created_at AS created_at
         FROM versions v
         JOIN packages p ON p.id = v.package_id
         JOIN publishers o ON o.id = p.owner_id
         ORDER BY v.created_at DESC
         LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the recent releases", error))
}

// ---------------------------------------------------------------------- keys

/// Binds a public key to a publisher.
///
/// # Errors
///
/// `E_CONFLICT` when the key is already bound, `E_DB` otherwise.
pub async fn add_signing_key(
    pool: &PgPool,
    publisher_id: i64,
    kind: &str,
    fingerprint: &str,
    public_key: &str,
    label: Option<&str>,
) -> Result<SigningKey, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot begin key registration", error))?;
    let key = sqlx::query_as::<_, SigningKey>(
        "INSERT INTO signing_keys (publisher_id, kind, fingerprint, public_key, label)
         VALUES ($1, $2, $3, $4, $5)
         RETURNING *",
    )
    .bind(publisher_id)
    .bind(kind)
    .bind(fingerprint)
    .bind(public_key)
    .bind(label)
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| {
        if let sqlx::Error::Database(ref database) = error
            && database.is_unique_violation()
        {
            return Error::new(
                crate::E_CONFLICT,
                format!(
                    "the key {fingerprint} is already bound to a publisher; a key may sign \
                         for one account only"
                ),
            );
        }
        sql_error("cannot bind the key", error)
    })?;
    log_key_change(&mut transaction, publisher_id, kind, fingerprint, "added").await?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit key registration", error))?;
    Ok(key)
}

/// Keeps a verified signing key active until the signed catalogue change commits.
///
/// # Errors
///
/// Returns `E_KEY` if the binding has been revoked and `E_DB` on a query failure.
pub async fn lock_active_key(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    key_id: i64,
) -> Result<(), Error> {
    let row =
        sqlx::query("SELECT id FROM signing_keys WHERE id = $1 AND revoked_at IS NULL FOR SHARE")
            .bind(key_id)
            .fetch_optional(&mut **transaction)
            .await
            .map_err(|error| sql_error("cannot lock the signing key", error))?;
    if row.is_none() {
        return Err(Error::new(
            aevia_registry_core::error::E_KEY,
            "the signing key is no longer active",
        ));
    }
    Ok(())
}

/// The live key with this fingerprint, if any.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn signing_key_by_fingerprint(
    pool: &PgPool,
    kind: &str,
    fingerprint: &str,
) -> Result<Option<SigningKey>, Error> {
    sqlx::query_as::<_, SigningKey>(
        "SELECT * FROM signing_keys
         WHERE kind = $1 AND fingerprint = $2 AND revoked_at IS NULL",
    )
    .bind(kind)
    .bind(fingerprint)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot read the key", error))
}

/// A published verification certificate, including any key retired for signing.
///
/// # Errors
///
/// Returns the database error when the certificate lookup fails.
pub async fn recorded_signing_key(
    pool: &PgPool,
    kind: &str,
    fingerprint: &str,
) -> Result<Option<SigningKey>, Error> {
    sqlx::query_as::<_, SigningKey>(
        "SELECT * FROM signing_keys WHERE kind = $1 AND fingerprint = $2",
    )
    .bind(kind)
    .bind(fingerprint)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot read the verification certificate", error))
}

/// A publisher's keys, newest first.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn signing_keys(
    pool: &PgPool,
    publisher_id: i64,
) -> Result<Vec<SigningKey>, Error> {
    sqlx::query_as::<_, SigningKey>(
        "SELECT * FROM signing_keys WHERE publisher_id = $1 ORDER BY created_at DESC",
    )
    .bind(publisher_id)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the keys", error))
}

/// Revokes one of a publisher's keys.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn revoke_signing_key(
    pool: &PgPool,
    publisher_id: i64,
    id: i64,
) -> Result<bool, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot begin key revocation", error))?;
    let revoked: Option<(String, String)> = sqlx::query_as(
        "UPDATE signing_keys SET revoked_at = now()
         WHERE id = $1 AND publisher_id = $2 AND revoked_at IS NULL
         RETURNING kind, fingerprint",
    )
    .bind(id)
    .bind(publisher_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot revoke the key", error))?;
    let Some((kind, fingerprint)) = revoked else {
        return Ok(false);
    };
    log_key_change(
        &mut transaction,
        publisher_id,
        &kind,
        &fingerprint,
        "revoked",
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit key revocation", error))?;
    Ok(true)
}

async fn log_key_change(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    publisher_id: i64,
    kind: &str,
    fingerprint: &str,
    action: &str,
) -> Result<(), Error> {
    let handle: String = sqlx::query_scalar("SELECT handle FROM publishers WHERE id = $1")
        .bind(publisher_id)
        .fetch_one(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot find the publisher of the signing key", error))?;
    append_log_in(
        transaction,
        "key",
        &format!("{handle} {action} a {kind} key"),
        serde_json::json!({
            "publisher": handle,
            "fingerprint": fingerprint,
            "kind": kind,
        }),
    )
    .await?;
    Ok(())
}

// ------------------------------------------------------------------ packages

/// A package by id.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn package(
    pool: &PgPool,
    id: i64,
) -> Result<Option<Package>, Error> {
    sqlx::query_as::<_, Package>("SELECT * FROM packages WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the package", error))
}

/// A package by owner and folded name.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn package_by_identity(
    pool: &PgPool,
    owner_id: i64,
    name_key: &str,
) -> Result<Option<Package>, Error> {
    sqlx::query_as::<_, Package>("SELECT * FROM packages WHERE owner_id = $1 AND name_key = $2")
        .bind(owner_id)
        .bind(name_key)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the package", error))
}

/// A package and its owner, by the owner's handle and the folded name.
///
/// Two queries rather than one join: `FromRow` maps a whole row, and a joined
/// row would need a third struct that exists only here. Two indexed lookups are
/// cheap, and the order of the owner lookup is fixed so a page never flips
/// between two owners with the same handle.
///
/// # Errors
///
/// `E_DB` when either query fails.
pub async fn package_by_handle(
    pool: &PgPool,
    owner_handle: &str,
    name_key: &str,
) -> Result<Option<(Package, Publisher)>, Error> {
    let Some(owner) = publisher_by_any_handle(pool, owner_handle).await? else {
        return Ok(None);
    };
    let package = package_by_identity(pool, owner.id, name_key).await?;
    Ok(package.map(|package| (package, owner)))
}

/// Creates a package row.
///
/// `name_key` is populated automatically by PostgreSQL 18 as a virtual
/// generated column (`lower(name)`).
///
/// # Errors
///
/// `E_CONFLICT` when the owner already has a package with that name.
pub async fn create_package(
    pool: &PgPool,
    owner_id: i64,
    name: &str,
) -> Result<Package, Error> {
    sqlx::query_as::<_, Package>(
        "INSERT INTO packages (owner_id, name) VALUES ($1, $2) RETURNING NEW.*",
    )
    .bind(owner_id)
    .bind(name)
    .fetch_one(pool)
    .await
    .map_err(|error| sql_error("cannot create the package", error))
}

/// Locks or creates the canonical package row in the publication transaction.
///
/// # Errors
///
/// `E_DB` when the package cannot be recorded.
pub async fn publication_package(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner_id: i64,
    name: &str,
) -> Result<Package, Error> {
    sqlx::query_as::<_, Package>(
        "INSERT INTO packages (owner_id, name) VALUES ($1, $2)
         ON CONFLICT (owner_id, name_key) DO UPDATE SET name = packages.name
         RETURNING *",
    )
    .bind(owner_id)
    .bind(name)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| sql_error("cannot reserve the publication package", error))
}

/// Cargo-style package metadata recorded during a publish.
#[derive(Clone, Copy, Debug, Default)]
pub struct PackageMetaUpdate<'a> {
    /// Language edition (`aevia.toml` `[package] edition`).
    pub edition: Option<&'a str>,
    /// Package authors (`aevia.toml` `[package] authors`).
    pub authors: &'a [String],
    /// Short description.
    pub description: Option<&'a str>,
    /// SPDX license expression.
    pub license: Option<&'a str>,
    /// Path to a custom license file inside the package.
    pub license_file: Option<&'a str>,
    /// Source repository URL.
    pub repository: Option<&'a str>,
    /// Project homepage URL.
    pub homepage: Option<&'a str>,
    /// Documentation URL.
    pub documentation: Option<&'a str>,
    /// Up to five search keywords.
    pub keywords: &'a [String],
    /// Up to five registry categories.
    pub categories: &'a [String],
}

/// Records the metadata a publish supplied.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn update_package_meta<'e, E: sqlx::PgExecutor<'e>>(
    pool: E,
    id: i64,
    meta: &PackageMetaUpdate<'_>,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE packages
         SET edition = COALESCE($2, edition),
             authors = CASE WHEN cardinality($3::text[]) > 0 THEN $3 ELSE authors END,
             description = COALESCE($4, description),
             license = COALESCE($5, license),
             license_file = COALESCE($6, license_file),
             repository = COALESCE($7, repository),
             homepage = COALESCE($8, homepage),
             documentation = COALESCE($9, documentation),
             keywords = CASE WHEN cardinality($10::text[]) > 0 THEN $10 ELSE keywords END,
             categories = CASE WHEN cardinality($11::text[]) > 0 THEN $11 ELSE categories END
         WHERE id = $1",
    )
    .bind(id)
    .bind(meta.edition)
    .bind(meta.authors)
    .bind(meta.description)
    .bind(meta.license)
    .bind(meta.license_file)
    .bind(meta.repository)
    .bind(meta.homepage)
    .bind(meta.documentation)
    .bind(meta.keywords)
    .bind(meta.categories)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot update the package", error))?;
    Ok(())
}

/// Bumps a package's `updated_at`.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn touch_package<'e, E: sqlx::PgExecutor<'e>>(
    pool: E,
    id: i64,
) -> Result<(), Error> {
    sqlx::query("UPDATE packages SET updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot touch the package", error))?;
    Ok(())
}

const SUMMARY_COLUMNS: &str = "p.id, p.owner_id, o.handle AS owner_handle, o.kind AS owner_kind,
    p.name, p.description, p.license, p.updated_at,
    (SELECT v.version FROM versions v
      WHERE v.package_id = p.id AND NOT v.yanked
      ORDER BY v.created_at DESC LIMIT 1) AS latest_version,
    (SELECT COALESCE(SUM(v.downloads), 0)::bigint FROM versions v WHERE v.package_id = p.id) AS downloads,
    EXISTS (SELECT 1 FROM versions v
             WHERE v.package_id = p.id AND v.docs_status = 'built') AS has_docs";

const PACKAGE_SEARCH_WHERE: &str = "(NOT $1 OR p.name ILIKE $2 ESCAPE '\\'
    OR COALESCE(p.description, '') ILIKE $2 ESCAPE '\\'
    OR EXISTS (SELECT 1 FROM unnest(p.keywords) k WHERE k ILIKE $2 ESCAPE '\\')
    OR EXISTS (SELECT 1 FROM unnest(p.categories) c WHERE c ILIKE $2 ESCAPE '\\'))";

/// A page of packages, with the total count.
///
/// # Errors
///
/// `E_DB` when either query fails.
pub async fn list_packages(
    pool: &PgPool,
    query: &str,
    sort: &str,
    limit: i64,
    offset: i64,
) -> Result<(Vec<PackageSummary>, i64), Error> {
    let trimmed = query.trim();
    let has_query = !trimmed.is_empty();
    let pattern = format!("%{}%", escape_like(trimmed));
    let order = match sort {
        | "downloads" => "downloads DESC, p.name_key ASC",
        | "name" => "p.name_key ASC, o.handle ASC",
        | _ => "p.updated_at DESC, p.name_key ASC",
    };
    let sql = format!(
        "SELECT {SUMMARY_COLUMNS}
         FROM packages p JOIN publishers o ON o.id = p.owner_id
         WHERE {PACKAGE_SEARCH_WHERE}
         ORDER BY {order}
         LIMIT $3 OFFSET $4"
    );
    // The only interpolated fragments are the column list, the fixed search
    // predicate and one of three hard-coded `ORDER BY` clauses; every value
    // arrives as a bind parameter.
    let items = sqlx::query_as::<_, PackageSummary>(sqlx::AssertSqlSafe(sql))
        .bind(has_query)
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(pool)
        .await
        .map_err(|error| sql_error("cannot list packages", error))?;
    let count_sql = format!("SELECT count(*) FROM packages p WHERE {PACKAGE_SEARCH_WHERE}");
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(count_sql))
        .bind(has_query)
        .bind(&pattern)
        .fetch_one(pool)
        .await
        .map_err(|error| sql_error("cannot count packages", error))?;
    Ok((items, total))
}

/// Every package a publisher owns, for the account page.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn packages_for_publisher(
    pool: &PgPool,
    publisher_id: i64,
) -> Result<Vec<PackageSummary>, Error> {
    let sql = format!(
        "SELECT {SUMMARY_COLUMNS}
         FROM packages p JOIN publishers o ON o.id = p.owner_id
         WHERE p.owner_id = $1
         ORDER BY p.updated_at DESC"
    );
    sqlx::query_as::<_, PackageSummary>(sqlx::AssertSqlSafe(sql))
        .bind(publisher_id)
        .fetch_all(pool)
        .await
        .map_err(|error| sql_error("cannot list the publisher's packages", error))
}

// ------------------------------------------------------------------ versions

/// Writes a new version and its dependency rows in one transaction.
///
/// # Errors
///
/// `E_CONFLICT` when the version already exists.
pub async fn insert_version(
    pool: &PgPool,
    new: &NewVersion<'_>,
) -> Result<Version, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot start the publish transaction", error))?;
    let version = insert_version_in(&mut transaction, new).await?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the version", error))?;
    Ok(version)
}

/// [`insert_version`] inside a transaction the caller owns, so the publish can
/// keep the catalogue, the archive file and the log entry in step.
///
/// # Errors
///
/// `E_CONFLICT` when the version already exists.
pub async fn insert_version_in(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    new: &NewVersion<'_>,
) -> Result<Version, Error> {
    let version = sqlx::query_as::<_, Version>(
        "INSERT INTO versions (
            package_id, version, checksum, size_bytes, manifest, dependencies, readme,
            published_by, key_kind, fingerprint, signature, statement, docs_status
         ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12,
                   CASE WHEN $13 THEN 'pending' ELSE 'skipped' END)
         RETURNING *",
    )
    .bind(new.package_id)
    .bind(new.version)
    .bind(new.checksum)
    .bind(new.size_bytes)
    .bind(&new.manifest)
    .bind(&new.dependencies)
    .bind(new.readme)
    .bind(new.published_by)
    .bind(new.key_kind)
    .bind(new.fingerprint)
    .bind(new.signature)
    .bind(new.statement)
    .bind(new.build_docs)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| sql_error("cannot record the version", error))?;
    for dependency in aevia_registry_core::index::deps_from_json(&new.dependencies) {
        sqlx::query(
            "INSERT INTO version_dependencies (version_id, dep_key, req, import)
             VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(version.id)
        .bind(dependency.package.to_ascii_lowercase())
        .bind(&dependency.req)
        .bind(&dependency.import)
        .execute(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot record a dependency", error))?;
    }
    Ok(version)
}

/// The newest non-yanked version of every package that depends on `dep_key`
/// (`owner/name`, name folded), at most `limit` packages.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn reverse_dependencies(
    pool: &PgPool,
    dep_key: &str,
    limit: i64,
) -> Result<Vec<crate::models::Dependent>, Error> {
    sqlx::query_as::<_, crate::models::Dependent>(
        "SELECT * FROM (
             SELECT DISTINCT ON (p.id)
                    o.handle AS owner_handle, p.name AS name, v.version AS version, d.req AS req
             FROM version_dependencies d
             JOIN versions v ON v.id = d.version_id
             JOIN packages p ON p.id = v.package_id
             JOIN publishers o ON o.id = p.owner_id
             WHERE d.dep_key = $1 AND NOT v.yanked
             ORDER BY p.id, v.created_at DESC
         ) AS newest
         ORDER BY owner_handle, name
         LIMIT $2",
    )
    .bind(dep_key)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the reverse dependencies", error))
}

/// How many distinct packages depend on `dep_key` through a non-yanked version.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn dependents_count(
    pool: &PgPool,
    dep_key: &str,
) -> Result<i64, Error> {
    let (count,): (i64,) = sqlx::query_as(
        "SELECT COUNT(DISTINCT v.package_id)
         FROM version_dependencies d JOIN versions v ON v.id = d.version_id
         WHERE d.dep_key = $1 AND NOT v.yanked",
    )
    .bind(dep_key)
    .fetch_one(pool)
    .await
    .map_err(|error| sql_error("cannot count the dependents", error))?;
    Ok(count)
}

/// Every version of a package, newest first.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn versions(
    pool: &PgPool,
    package_id: i64,
) -> Result<Vec<Version>, Error> {
    sqlx::query_as::<_, Version>(
        "SELECT * FROM versions WHERE package_id = $1 ORDER BY created_at DESC",
    )
    .bind(package_id)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the versions", error))
}

/// One version by number.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn version(
    pool: &PgPool,
    package_id: i64,
    version: &str,
) -> Result<Option<Version>, Error> {
    sqlx::query_as::<_, Version>("SELECT * FROM versions WHERE package_id = $1 AND version = $2")
        .bind(package_id)
        .bind(version)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the version", error))
}

/// The newest version that is not yanked.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn latest_version(
    pool: &PgPool,
    package_id: i64,
) -> Result<Option<Version>, Error> {
    sqlx::query_as::<_, Version>(
        "SELECT * FROM versions WHERE package_id = $1 AND NOT yanked
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(package_id)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot read the latest version", error))
}

/// Sets or clears the yank flag, returning the updated version and whether the
/// state actually changed (via PostgreSQL 18 `RETURNING OLD` / `NEW`).
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn set_yanked_with_changed<'e, E: sqlx::PgExecutor<'e>>(
    pool: E,
    package_id: i64,
    version: &str,
    yanked: bool,
) -> Result<Option<(Version, bool)>, Error> {
    let row = sqlx::query(
        "UPDATE versions
         SET yanked = $3, yanked_at = CASE WHEN $3 THEN now() ELSE NULL END
         WHERE package_id = $1 AND version = $2
         RETURNING (OLD.yanked IS DISTINCT FROM NEW.yanked) AS changed, NEW.*",
    )
    .bind(package_id)
    .bind(version)
    .bind(yanked)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot change the yank flag", error))?;

    row.map(|row| {
        let changed: bool = row
            .try_get("changed")
            .map_err(|error| sql_error("cannot read yank transition flag", error))?;
        let version = Version::from_row(&row)
            .map_err(|error| sql_error("cannot decode yanked version", error))?;
        Ok((version, changed))
    })
    .transpose()
}

/// Locks a package before altering one of its versions.
///
/// # Errors
///
/// `E_DB` when the row cannot be locked.
pub async fn lock_package(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    package_id: i64,
) -> Result<(), Error> {
    sqlx::query("SELECT id FROM packages WHERE id = $1 FOR UPDATE")
        .bind(package_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot lock the package", error))?;
    Ok(())
}

/// Sets or clears the yank flag.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn set_yanked<'e, E: sqlx::PgExecutor<'e>>(
    pool: E,
    package_id: i64,
    version: &str,
    yanked: bool,
) -> Result<Option<Version>, Error> {
    Ok(set_yanked_with_changed(pool, package_id, version, yanked)
        .await?
        .map(|(version, _)| version))
}

/// Records the outcome of building documentation.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn set_docs_status<'e, E: sqlx::PgExecutor<'e>>(
    executor: E,
    version_id: i64,
    status: &str,
    error: Option<&str>,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE versions
         SET docs_status = $2,
             docs_error = $3,
             docs_generated_at = CASE WHEN $2 = 'built' THEN now() ELSE docs_generated_at END
         WHERE id = $1",
    )
    .bind(version_id)
    .bind(status)
    .bind(error)
    .execute(executor)
    .await
    .map_err(|error| sql_error("cannot record the documentation state", error))?;
    Ok(())
}

/// Counts one download.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn increment_downloads(
    pool: &PgPool,
    version_id: i64,
) -> Result<(), Error> {
    sqlx::query("UPDATE versions SET downloads = downloads + 1 WHERE id = $1")
        .bind(version_id)
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot count the download", error))?;
    Ok(())
}

/// Adds a batch of download counts grouped by version.
///
/// # Errors
///
/// Returns the database error when the counts cannot be added.
pub async fn increment_download_batch(
    pool: &PgPool,
    versions: &[i64],
    counts: &[i64],
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE versions v SET downloads = v.downloads + batch.downloads
         FROM unnest($1::bigint[], $2::bigint[]) AS batch(id, downloads)
         WHERE v.id = batch.id",
    )
    .bind(versions)
    .bind(counts)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot count the downloads", error))?;
    Ok(())
}

/// Downloads across every version of a package.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn package_downloads(
    pool: &PgPool,
    package_id: i64,
) -> Result<i64, Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(downloads), 0)::bigint FROM versions WHERE package_id = $1",
    )
    .bind(package_id)
    .fetch_one(pool)
    .await
    .map_err(|error| sql_error("cannot sum the downloads", error))
}

/// The versions of a package that have documentation, newest first.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn versions_with_docs(
    pool: &PgPool,
    package_id: i64,
) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT version FROM versions
         WHERE package_id = $1 AND docs_status = 'built'
         ORDER BY created_at DESC",
    )
    .bind(package_id)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot list the documented versions", error))
}

// ---------------------------------------------------------------------- docs

/// Claims the earliest pending documentation job until the transaction ends.
///
/// # Errors
///
/// `E_DB` when the queue cannot be read.
pub async fn next_docs_job(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>
) -> Result<Option<DocsJob>, Error> {
    sqlx::query_as(
        "SELECT v.id AS version_id, v.version, v.checksum, o.handle AS owner, p.name
         FROM versions v
         JOIN packages p ON p.id = v.package_id
         JOIN publishers o ON o.id = p.owner_id
         WHERE v.docs_status = 'pending'
         ORDER BY v.id
         LIMIT 1
         FOR UPDATE OF v SKIP LOCKED",
    )
    .fetch_optional(&mut **transaction)
    .await
    .map_err(|error| sql_error("cannot claim a documentation job", error))
}

/// Replaces every page of a version's documentation in one transaction.
///
/// A rebuild writes the whole set: a page that no longer exists must disappear,
/// and a half-applied rebuild would serve a sidebar that disagrees with the
/// page next to it.
///
/// # Errors
///
/// `E_DB` when the transaction fails.
pub async fn replace_docs(
    pool: &PgPool,
    version_id: i64,
    pages: &[DocsPage],
) -> Result<(), Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot start the documentation transaction", error))?;
    replace_docs_in(&mut transaction, version_id, pages).await?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the documentation", error))?;
    Ok(())
}

/// Replaces a version's documentation inside an existing transaction.
///
/// # Errors
///
/// `E_DB` when the existing pages cannot be replaced.
pub async fn replace_docs_in(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    version_id: i64,
    pages: &[DocsPage],
) -> Result<(), Error> {
    sqlx::query("DELETE FROM docs_pages WHERE version_id = $1")
        .bind(version_id)
        .execute(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot clear the documentation", error))?;

    // PostgreSQL accepts at most 65535 parameters in one statement.
    for batch in pages.chunks(4096) {
        let mut insert = sqlx::QueryBuilder::new(
            "INSERT INTO docs_pages (version_id, path, title, html, decls, undocumented, source_file) ",
        );
        insert.push_values(batch, |mut row, page| {
            row.push_bind(version_id)
                .push_bind(&page.path)
                .push_bind(&page.title)
                .push_bind(&page.html)
                .push_bind(page.decls)
                .push_bind(page.undocumented)
                .push_bind(&page.source_file);
        });
        insert
            .build()
            .execute(&mut **transaction)
            .await
            .map_err(|error| sql_error("cannot write documentation pages", error))?;
    }
    Ok(())
}

/// Every page of a version's documentation, the landing page first.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn docs_pages(
    pool: &PgPool,
    version_id: i64,
) -> Result<Vec<DocsPage>, Error> {
    sqlx::query_as::<_, DocsPage>(
        "SELECT * FROM docs_pages WHERE version_id = $1 ORDER BY (path = '') DESC, path ASC",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the documentation", error))
}

/// The module sidebar without reading any rendered HTML.
///
/// # Errors
///
/// `E_DB` when the module outline cannot be read.
pub async fn docs_outline(
    pool: &PgPool,
    version_id: i64,
) -> Result<Vec<ModuleLink>, Error> {
    let rows = sqlx::query_as::<_, (String, i32, i32)>(
        "SELECT path, decls, undocumented FROM docs_pages
         WHERE version_id = $1 AND path <> '' ORDER BY path",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the documentation outline", error))?;
    Ok(rows
        .into_iter()
        .map(|(path, decls, undocumented)| {
            ModuleLink {
                path,
                decls: usize::try_from(decls).unwrap_or(0),
                undocumented: usize::try_from(undocumented).unwrap_or(0),
            }
        })
        .collect())
}

/// One page of a version's documentation.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn docs_page(
    pool: &PgPool,
    version_id: i64,
    path: &str,
) -> Result<Option<DocsPage>, Error> {
    sqlx::query_as::<_, DocsPage>("SELECT * FROM docs_pages WHERE version_id = $1 AND path = $2")
        .bind(version_id)
        .bind(path)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the documentation page", error))
}

// ---------------------------------------------------------------- challenges

/// Stores a challenge for a statement the server just issued.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn create_challenge(
    pool: &PgPool,
    nonce: &str,
    kind: &str,
    statement: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO challenges (nonce, kind, statement, expires_at) VALUES ($1, $2, $3, $4)",
    )
    .bind(nonce)
    .bind(kind)
    .bind(statement)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot record the challenge", error))?;
    Ok(())
}

/// Spends a nonce, returning the challenge it belonged to.
///
/// `None` means the nonce is unknown, expired, of the wrong kind, or already
/// spent — the caller must not distinguish those cases to the client.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn consume_challenge(
    pool: &PgPool,
    nonce: &str,
    kind: &str,
) -> Result<Option<Challenge>, Error> {
    sqlx::query_as::<_, Challenge>(
        "UPDATE challenges SET consumed_at = now()
         WHERE nonce = $1 AND kind = $2 AND consumed_at IS NULL AND expires_at > now()
         RETURNING *",
    )
    .bind(nonce)
    .bind(kind)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot spend the challenge", error))
}

/// Deletes challenges that expired more than an hour ago.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn purge_expired(pool: &PgPool) -> Result<(), Error> {
    sqlx::query("DELETE FROM challenges WHERE expires_at < now() - interval '1 hour'")
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot purge challenges", error))?;
    sqlx::query("DELETE FROM sessions WHERE expires_at < now()")
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot purge sessions", error))?;
    sqlx::query("DELETE FROM device_codes WHERE expires_at < now() - interval '1 day'")
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot purge device codes", error))?;
    sqlx::query("DELETE FROM oauth_states WHERE expires_at < now()")
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot purge oauth states", error))?;
    sqlx::query("DELETE FROM webauthn_challenges WHERE expires_at < now()")
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot purge webauthn challenges", error))?;
    Ok(())
}

// -------------------------------------------------------------------- device

/// Records a device authorisation request.
///
/// # Errors
///
/// `E_DB` when the query fails.
#[allow(clippy::too_many_arguments)]
pub async fn create_device(
    pool: &PgPool,
    device_code: &str,
    user_code: &str,
    key_kind: &str,
    public_key: &str,
    fingerprint: &str,
    label: Option<&str>,
    expires_at: DateTime<Utc>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO device_codes
            (device_code, user_code, key_kind, public_key, fingerprint, label, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(device_code)
    .bind(user_code)
    .bind(key_kind)
    .bind(public_key)
    .bind(fingerprint)
    .bind(label)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot record the device code", error))?;
    Ok(())
}

/// A device request by its secret code.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn device_by_code(
    pool: &PgPool,
    device_code: &str,
) -> Result<Option<DeviceCode>, Error> {
    sqlx::query_as::<_, DeviceCode>("SELECT * FROM device_codes WHERE device_code = $1")
        .bind(device_code)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the device code", error))
}

/// A device request by the code a human types.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn device_by_user_code(
    pool: &PgPool,
    user_code: &str,
) -> Result<Option<DeviceCode>, Error> {
    sqlx::query_as::<_, DeviceCode>("SELECT * FROM device_codes WHERE user_code = $1")
        .bind(user_code)
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the device code", error))
}

/// Marks a device request approved and binds its key.
///
/// # Errors
///
/// `E_CONFLICT` when the key is already bound elsewhere, `E_DB` otherwise.
pub async fn approve_device(
    pool: &PgPool,
    device_code: &str,
    publisher_id: i64,
) -> Result<bool, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot start the approval transaction", error))?;
    // Claim the pending code and read its key fields atomically in one query
    // using PostgreSQL 18 `RETURNING NEW.*` rather than a separate pre-read.
    let approved: Option<DeviceCode> = sqlx::query_as(
        "UPDATE device_codes SET status = 'approved', publisher_id = $2
         WHERE device_code = $1 AND status = 'pending' AND expires_at > now()
         RETURNING NEW.*",
    )
    .bind(device_code)
    .bind(publisher_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot approve the device code", error))?;
    let Some(device) = approved else {
        return Ok(false);
    };
    let bound = sqlx::query(
        "INSERT INTO signing_keys (publisher_id, kind, fingerprint, public_key, label)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (kind, fingerprint) DO UPDATE
            SET revoked_at = NULL, label = COALESCE(EXCLUDED.label, signing_keys.label)
            WHERE signing_keys.publisher_id = EXCLUDED.publisher_id
              AND (signing_keys.revoked_at IS NULL OR signing_keys.revoked_at < $6)",
    )
    .bind(publisher_id)
    .bind(&device.key_kind)
    .bind(&device.fingerprint)
    .bind(&device.public_key)
    .bind(device.label.as_deref())
    .bind(device.created_at)
    .execute(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot bind the key", error))?;
    if bound.rows_affected() != 1 {
        return Err(Error::new(
            crate::E_CONFLICT,
            "the key belongs to another account or was revoked after this approval request",
        ));
    }
    log_key_change(
        &mut transaction,
        publisher_id,
        &device.key_kind,
        &device.fingerprint,
        "bound",
    )
    .await?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the approval", error))?;
    Ok(true)
}

/// Marks a device request denied.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn deny_device(
    pool: &PgPool,
    device_code: &str,
) -> Result<bool, Error> {
    let result = sqlx::query(
        "UPDATE device_codes SET status = 'denied'
         WHERE device_code = $1 AND status = 'pending'",
    )
    .bind(device_code)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot deny the device code", error))?;
    Ok(result.rows_affected() == 1)
}

// ------------------------------------------------------------------ sessions

/// Records a browser session.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn create_session(
    pool: &PgPool,
    id: &str,
    publisher_id: i64,
    expires_at: DateTime<Utc>,
    user_agent: Option<&str>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO sessions (id, publisher_id, expires_at, user_agent)
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(publisher_id)
    .bind(expires_at)
    .bind(user_agent)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot record the session", error))?;
    Ok(())
}

/// The session and the publisher behind it, if it is still live.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn session_publisher(
    pool: &PgPool,
    id: &str,
) -> Result<Option<(Session, Publisher)>, Error> {
    let session =
        sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE id = $1 AND expires_at > now()")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|error| sql_error("cannot read the session", error))?;
    let Some(session) = session else {
        return Ok(None);
    };
    let Some(publisher) = publisher(pool, session.publisher_id).await? else {
        return Ok(None);
    };
    if publisher.kind == "github" && publisher.github_id.is_none() && publisher.orcid_id.is_none() {
        return Ok(None);
    }
    Ok(Some((session, publisher)))
}

/// Ends a session.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn delete_session(
    pool: &PgPool,
    id: &str,
) -> Result<(), Error> {
    sqlx::query("DELETE FROM sessions WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot end the session", error))?;
    Ok(())
}

// --------------------------------------------------------------- oauth state

/// Records an OAuth `state` value.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn create_oauth_state(
    pool: &PgPool,
    state: &str,
    provider: &str,
    redirect: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), Error> {
    create_oauth_state_for_link(pool, state, provider, redirect, None, expires_at).await
}

/// Records an OAuth `state` value, optionally carrying a publisher ID for account linking.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn create_oauth_state_for_link(
    pool: &PgPool,
    state: &str,
    provider: &str,
    redirect: &str,
    link_publisher_id: Option<i64>,
    expires_at: DateTime<Utc>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO oauth_states (state, provider, redirect, link_publisher_id, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(state)
    .bind(provider)
    .bind(redirect)
    .bind(link_publisher_id)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot record the OAuth state", error))?;
    Ok(())
}

/// Spends an OAuth `state` value, returning where to send the browser next.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn take_oauth_state(
    pool: &PgPool,
    state: &str,
    provider: &str,
) -> Result<Option<String>, Error> {
    Ok(take_oauth_state_with_link(pool, state, provider)
        .await?
        .map(|(redirect, _)| redirect))
}

/// Spends an OAuth `state` value, returning `(redirect, link_publisher_id)`.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn take_oauth_state_with_link(
    pool: &PgPool,
    state: &str,
    provider: &str,
) -> Result<Option<(String, Option<i64>)>, Error> {
    let row: Option<(String, Option<i64>)> = sqlx::query_as(
        "DELETE FROM oauth_states
         WHERE state = $1 AND provider = $2 AND expires_at > now()
         RETURNING redirect, link_publisher_id",
    )
    .bind(state)
    .bind(provider)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot spend the OAuth state", error))?;
    Ok(row)
}

// ---------------------------------------------------------------- membership

/// Starts a fresh GitHub membership observation and invalidates its previous grants.
///
/// # Errors
///
/// Returns an error for an unbound publisher or when the change cannot be saved.
pub async fn begin_membership_refresh(
    pool: &PgPool,
    publisher_id: i64,
) -> Result<i64, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot begin the GitHub membership check", error))?;
    let generation = sqlx::query_scalar::<_, i64>(
        "UPDATE publishers SET github_membership_generation = github_membership_generation + 1
         WHERE id = $1 AND kind IN ('github', 'orcid') AND github_id IS NOT NULL
         RETURNING github_membership_generation",
    )
    .bind(publisher_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot start the GitHub membership check", error))?
    .ok_or_else(|| {
        Error::new(
            "E_FORBIDDEN",
            "the publisher has no verified GitHub account",
        )
    })?;
    sqlx::query("DELETE FROM org_members WHERE publisher_id = $1")
        .bind(publisher_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| {
            sql_error(
                "cannot invalidate previous GitHub organisation grants",
                error,
            )
        })?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the GitHub membership check", error))?;
    Ok(generation)
}

/// Records the current observation's active, verified GitHub organisation grants.
///
/// A newer observation supersedes any older result. Organisations with reserved
/// namespaces and no matching provider ID do not receive an automatic binding.
///
/// # Errors
///
/// Returns the database error when the refreshed grants cannot be stored.
pub async fn finish_membership_refresh(
    pool: &PgPool,
    publisher_id: i64,
    generation: i64,
    organisations: &[GithubOrganisation],
) -> Result<(), Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot begin the membership update", error))?;
    let current = sqlx::query_scalar::<_, i64>(
        "UPDATE publishers SET github_membership_generation = github_membership_generation + 1
         WHERE id = $1 AND kind IN ('github', 'orcid') AND github_id IS NOT NULL
           AND github_membership_generation = $2
         RETURNING id",
    )
    .bind(publisher_id)
    .bind(generation)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot lock the current GitHub membership check", error))?;
    if current.is_none() {
        return Ok(());
    }
    let mut organisations: Vec<_> = organisations.iter().collect();
    organisations.sort_unstable_by_key(|organisation| organisation.github_id);
    for organisation in organisations {
        let Some(owner) = upsert_github_publisher(
            &mut transaction,
            "github-org",
            organisation.github_id,
            &organisation.login,
            None,
            organisation.avatar_url.as_deref(),
        )
        .await?
        else {
            continue;
        };
        sqlx::query(
            "INSERT INTO org_members (org_id, publisher_id) VALUES ($1, $2)
             ON CONFLICT (org_id, publisher_id) DO NOTHING",
        )
        .bind(owner.id)
        .bind(publisher_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| sql_error("cannot store the verified GitHub organisation grant", error))?;
    }
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit verified GitHub organisation grants", error))?;
    Ok(())
}

/// The publisher id a bound signing key may publish under for the requested namespace.
///
/// A personal scope follows the signing key's publisher row. An organisation
/// scope also requires a current grant between its bound GitHub identities.
///
/// # Errors
///
/// Returns the database error when the namespace or its grants cannot be read.
pub async fn resolve_publishing_owner(
    pool: &PgPool,
    publisher_id: i64,
    owner_handle: &str,
) -> Result<Option<i64>, Error> {
    sqlx::query_scalar(
        "WITH owner AS (
            SELECT id, kind, github_id FROM publishers WHERE lower(handle) = lower($2)
            ORDER BY CASE kind WHEN 'github' THEN 0 WHEN 'orcid' THEN 1 ELSE 2 END, id
            LIMIT 1
         )
         SELECT owner.id FROM owner
         WHERE (owner.id = $1 AND owner.kind IN ('github', 'orcid'))
            OR (owner.kind = 'github-org' AND owner.github_id IS NOT NULL AND EXISTS (
                SELECT 1 FROM org_members m JOIN publishers member ON member.id = m.publisher_id
                WHERE m.org_id = owner.id AND m.publisher_id = $1
                  AND member.kind IN ('github', 'orcid') AND member.github_id IS NOT NULL
                  AND m.checked_at > now() - interval '1 day'
            ))",
    )
    .bind(publisher_id)
    .bind(owner_handle)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot resolve the publishing identity", error))
}

// ------------------------------------------------ linked identities & profile

/// Links a verified ORCID iD to an existing publisher account.
///
/// Returns [`LinkOutcome::Conflict`] if another publisher already holds `orcid_id`.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn link_orcid_to_publisher(
    pool: &PgPool,
    publisher_id: i64,
    orcid_id: &str,
    display_name: Option<&str>,
) -> Result<LinkOutcome, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot start the ORCID link transaction", error))?;
    let conflict: Option<i64> =
        sqlx::query_scalar("SELECT id FROM publishers WHERE orcid_id = $1 AND id <> $2 LIMIT 1")
            .bind(orcid_id)
            .bind(publisher_id)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(|error| sql_error("cannot check existing ORCID links", error))?;
    if conflict.is_some() {
        return Ok(LinkOutcome::Conflict);
    }
    let updated = sqlx::query(
        "UPDATE publishers
         SET orcid_id = $2,
             display_name = COALESCE(display_name, $3)
         WHERE id = $1 AND kind IN ('github', 'orcid')",
    )
    .bind(publisher_id)
    .bind(orcid_id)
    .bind(display_name)
    .execute(&mut *transaction)
    .await;
    let result = match updated {
        | Ok(res) => res,
        | Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
            return Ok(LinkOutcome::Conflict);
        },
        | Err(error) => return Err(sql_error("cannot link the ORCID iD", error)),
    };
    if result.rows_affected() != 1 {
        return Err(Error::new(
            "E_FORBIDDEN",
            "cannot update ORCID link for this publisher",
        ));
    }
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the ORCID link", error))?;
    Ok(LinkOutcome::Linked)
}

/// Links a verified GitHub account to an existing publisher account.
///
/// Returns [`LinkOutcome::Conflict`] if another publisher already holds `github_id`.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn link_github_to_publisher(
    pool: &PgPool,
    publisher_id: i64,
    github_id: i64,
    login: &str,
    display_name: Option<&str>,
    avatar_url: Option<&str>,
) -> Result<LinkOutcome, Error> {
    if github_id <= 0 {
        return Err(Error::new("E_FORBIDDEN", "invalid GitHub account ID"));
    }
    let normalized_login = login.to_ascii_lowercase();
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot start the GitHub link transaction", error))?;
    let conflict: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM publishers
         WHERE kind IN ('github', 'orcid') AND github_id = $1 AND id <> $2
         LIMIT 1",
    )
    .bind(github_id)
    .bind(publisher_id)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot check existing GitHub links", error))?;
    if conflict.is_some() {
        return Ok(LinkOutcome::Conflict);
    }
    let updated = sqlx::query(
        "UPDATE publishers
         SET github_id = $2,
             github_login = $3,
             display_name = COALESCE(display_name, $4),
             avatar_url = COALESCE(avatar_url, $5)
         WHERE id = $1 AND kind IN ('github', 'orcid')",
    )
    .bind(publisher_id)
    .bind(github_id)
    .bind(&normalized_login)
    .bind(display_name)
    .bind(avatar_url)
    .execute(&mut *transaction)
    .await;
    let result = match updated {
        | Ok(res) => res,
        | Err(sqlx::Error::Database(db)) if db.is_unique_violation() => {
            return Ok(LinkOutcome::Conflict);
        },
        | Err(error) => return Err(sql_error("cannot link the GitHub account", error)),
    };
    if result.rows_affected() != 1 {
        return Err(Error::new(
            "E_FORBIDDEN",
            "cannot update GitHub link for this publisher",
        ));
    }
    sqlx::query("DELETE FROM org_members WHERE publisher_id = $1")
        .bind(publisher_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| sql_error("cannot clear prior GitHub organisation grants", error))?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the GitHub link", error))?;
    Ok(LinkOutcome::Linked)
}

/// Unlinks a secondary ORCID iD from a GitHub-primary publisher.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn unlink_orcid_from_publisher(
    pool: &PgPool,
    publisher_id: i64,
) -> Result<bool, Error> {
    let result = sqlx::query(
        "UPDATE publishers SET orcid_id = NULL
         WHERE id = $1 AND kind IN ('github', 'orcid') AND orcid_id IS NOT NULL AND github_id IS NOT NULL",
    )
    .bind(publisher_id)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot unlink the ORCID iD", error))?;
    Ok(result.rows_affected() == 1)
}

/// Unlinks a GitHub account (and its org grants) when another sign-in identity remains bound.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn unlink_github_from_publisher(
    pool: &PgPool,
    publisher_id: i64,
) -> Result<bool, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot start the GitHub unlink transaction", error))?;
    let result = sqlx::query(
        "UPDATE publishers SET github_id = NULL, github_login = NULL
         WHERE id = $1 AND kind IN ('github', 'orcid') AND github_id IS NOT NULL AND orcid_id IS NOT NULL",
    )
    .bind(publisher_id)
    .execute(&mut *transaction)
    .await
    .map_err(|error| sql_error("cannot unlink the GitHub account", error))?;
    if result.rows_affected() == 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM org_members WHERE publisher_id = $1")
        .bind(publisher_id)
        .execute(&mut *transaction)
        .await
        .map_err(|error| sql_error("cannot clear GitHub organisation grants", error))?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the GitHub unlink", error))?;
    Ok(true)
}

/// Updates a publisher's public profile fields.
///
/// # Errors
///
/// `E_DB` when the update fails.
pub async fn update_publisher_profile(
    pool: &PgPool,
    publisher_id: i64,
    update: &ProfileUpdate<'_>,
) -> Result<Publisher, Error> {
    sqlx::query_as::<_, Publisher>(
        "UPDATE publishers
         SET display_name = $2,
             status_text = $3,
             bio = $4,
             about = $5,
             affiliation = $6,
             location = $7,
             public_email = $8,
             website = $9,
             social_links = $10
         WHERE id = $1
         RETURNING *",
    )
    .bind(publisher_id)
    .bind(update.display_name)
    .bind(update.status_text)
    .bind(update.bio)
    .bind(update.about)
    .bind(update.affiliation)
    .bind(update.location)
    .bind(update.public_email)
    .bind(update.website)
    .bind(&update.social_links)
    .fetch_one(pool)
    .await
    .map_err(|error| sql_error("cannot update the publisher profile", error))
}

/// Lists public publisher handles for sitemap generation, newest first.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn list_public_publishers(
    pool: &PgPool,
    limit: i64,
) -> Result<Vec<String>, Error> {
    sqlx::query_scalar(
        "SELECT handle FROM publishers
         WHERE kind IN ('github', 'orcid', 'github-org')
         ORDER BY created_at DESC
         LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot list public publishers", error))
}

// --------------------------------------------------------- passkeys & webauthn

/// Stores a single-use WebAuthn registration or login challenge.
///
/// # Errors
///
/// `E_DB` when the insert fails.
pub async fn create_webauthn_challenge(
    pool: &PgPool,
    id: &str,
    kind: &str,
    challenge: &str,
    publisher_id: Option<i64>,
    redirect: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO webauthn_challenges (id, kind, challenge, publisher_id, redirect, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(kind)
    .bind(challenge)
    .bind(publisher_id)
    .bind(redirect)
    .bind(expires_at)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot record the WebAuthn challenge", error))?;
    Ok(())
}

/// Atomically consumes a live WebAuthn challenge.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn consume_webauthn_challenge(
    pool: &PgPool,
    id: &str,
    kind: &str,
) -> Result<Option<WebAuthnChallenge>, Error> {
    sqlx::query_as::<_, WebAuthnChallenge>(
        "DELETE FROM webauthn_challenges
         WHERE id = $1 AND kind = $2 AND expires_at > now()
         RETURNING *",
    )
    .bind(id)
    .bind(kind)
    .fetch_optional(pool)
    .await
    .map_err(|error| sql_error("cannot consume the WebAuthn challenge", error))
}

/// Registers a new FIDO2 passkey for a publisher.
///
/// # Errors
///
/// `E_CONFLICT` if the credential is already registered, `E_DB` otherwise.
#[allow(clippy::too_many_arguments)]
pub async fn add_passkey(
    pool: &PgPool,
    publisher_id: i64,
    credential_id: &[u8],
    cose_alg: i32,
    public_key_cbor: &[u8],
    sign_count: i64,
    transports: &[String],
    label: Option<&str>,
) -> Result<Passkey, Error> {
    sqlx::query_as::<_, Passkey>(
        "INSERT INTO passkeys
            (publisher_id, credential_id, cose_alg, public_key_cbor, sign_count, transports, label)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING *",
    )
    .bind(publisher_id)
    .bind(credential_id)
    .bind(cose_alg)
    .bind(public_key_cbor)
    .bind(sign_count)
    .bind(transports)
    .bind(label)
    .fetch_one(pool)
    .await
    .map_err(|error| sql_error("cannot register the passkey", error))
}

/// Lists all passkeys registered to a publisher, newest first.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn passkeys_for_publisher(
    pool: &PgPool,
    publisher_id: i64,
) -> Result<Vec<Passkey>, Error> {
    sqlx::query_as::<_, Passkey>(
        "SELECT * FROM passkeys WHERE publisher_id = $1 ORDER BY created_at DESC",
    )
    .bind(publisher_id)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot list passkeys", error))
}

/// Looks up a passkey and its owning publisher by raw credential ID.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn passkey_by_credential_id(
    pool: &PgPool,
    credential_id: &[u8],
) -> Result<Option<(Passkey, Publisher)>, Error> {
    let Some(passkey) =
        sqlx::query_as::<_, Passkey>("SELECT * FROM passkeys WHERE credential_id = $1")
            .bind(credential_id)
            .fetch_optional(pool)
            .await
            .map_err(|error| sql_error("cannot look up the passkey", error))?
    else {
        return Ok(None);
    };
    let Some(owner) = publisher(pool, passkey.publisher_id).await? else {
        return Ok(None);
    };
    Ok(Some((passkey, owner)))
}

/// Updates a passkey's signature counter and last-used timestamp after a successful login.
///
/// # Errors
///
/// `E_DB` when the update fails.
pub async fn record_passkey_use(
    pool: &PgPool,
    passkey_id: i64,
    new_sign_count: i64,
) -> Result<(), Error> {
    sqlx::query(
        "UPDATE passkeys SET sign_count = GREATEST(sign_count, $2), last_used_at = now() WHERE id = $1",
    )
    .bind(passkey_id)
    .bind(new_sign_count)
    .execute(pool)
    .await
    .map_err(|error| sql_error("cannot update passkey usage", error))?;
    Ok(())
}

/// Deletes a passkey owned by `publisher_id`.
///
/// # Errors
///
/// `E_DB` when the delete fails.
pub async fn delete_passkey(
    pool: &PgPool,
    publisher_id: i64,
    passkey_id: i64,
) -> Result<bool, Error> {
    let result = sqlx::query("DELETE FROM passkeys WHERE id = $1 AND publisher_id = $2")
        .bind(passkey_id)
        .bind(publisher_id)
        .execute(pool)
        .await
        .map_err(|error| sql_error("cannot delete the passkey", error))?;
    Ok(result.rows_affected() == 1)
}

// ----------------------------------------------------------------------- log

/// Appends one link to the transparency log.
///
/// The lock is a transaction-scoped advisory lock on a fixed key: it serialises
/// appenders without blocking readers, and it is released even if the process
/// dies mid-transaction.
///
/// # Errors
///
/// `E_DB` when the transaction fails.
pub async fn append_log(
    pool: &PgPool,
    kind: &str,
    summary: &str,
    payload: serde_json::Value,
) -> Result<LogEntry, Error> {
    let mut transaction = pool
        .begin()
        .await
        .map_err(|error| sql_error("cannot start the log transaction", error))?;
    let entry = append_log_in(&mut transaction, kind, summary, payload).await?;
    transaction
        .commit()
        .await
        .map_err(|error| sql_error("cannot commit the log entry", error))?;
    Ok(entry)
}

/// [`append_log`] inside a transaction the caller owns. The advisory lock is
/// held until that transaction ends, so the catalogue change and its log link
/// become visible together or not at all.
///
/// # Errors
///
/// `E_DB` when a statement fails.
pub async fn append_log_in(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    kind: &str,
    summary: &str,
    payload: serde_json::Value,
) -> Result<LogEntry, Error> {
    // 0x6165766961 = "aevia", so the lock id is recognisable in pg_locks.
    sqlx::query("SELECT pg_advisory_xact_lock(1634759273)")
        .execute(&mut **transaction)
        .await
        .map_err(|error| sql_error("cannot lock the log", error))?;
    let head: Option<(i64, String)> =
        sqlx::query_as("SELECT seq, entry_hash FROM publish_log ORDER BY seq DESC LIMIT 1")
            .fetch_optional(&mut **transaction)
            .await
            .map_err(|error| sql_error("cannot read the log head", error))?;
    let prev_hash = head
        .as_ref()
        .map_or_else(|| "0".repeat(64), |(_, hash)| hash.clone());
    let payload_text = serde_json::to_string(&payload)
        .map_err(|error| Error::json("cannot serialise a log payload", &error))?;
    let mut hasher = sha2::Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"\n");
    hasher.update(kind.as_bytes());
    hasher.update(b"\n");
    hasher.update(summary.as_bytes());
    hasher.update(b"\n");
    hasher.update(payload_text.as_bytes());
    let entry_hash = hex::encode(hasher.finalize());
    sqlx::query_as::<_, LogEntry>(
        "INSERT INTO publish_log (kind, summary, payload, prev_hash, entry_hash)
         VALUES ($1, $2, $3, $4, $5) RETURNING *",
    )
    .bind(kind)
    .bind(summary)
    .bind(&payload)
    .bind(&prev_hash)
    .bind(&entry_hash)
    .fetch_one(&mut **transaction)
    .await
    .map_err(|error| sql_error("cannot append to the log", error))
}

/// Log entries from `from_seq`, oldest first.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn log_entries(
    pool: &PgPool,
    from_seq: i64,
    limit: i64,
) -> Result<Vec<LogEntry>, Error> {
    sqlx::query_as::<_, LogEntry>(
        "SELECT * FROM publish_log WHERE seq >= $1 ORDER BY seq ASC LIMIT $2",
    )
    .bind(from_seq)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the log", error))
}

/// The newest log entry.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn log_head(pool: &PgPool) -> Result<Option<LogEntry>, Error> {
    sqlx::query_as::<_, LogEntry>("SELECT * FROM publish_log ORDER BY seq DESC LIMIT 1")
        .fetch_optional(pool)
        .await
        .map_err(|error| sql_error("cannot read the log head", error))
}

#[derive(sqlx::FromRow)]
struct LogPageRow {
    is_head: bool,
    seq: i64,
    kind: String,
    summary: String,
    prev_hash: String,
    entry_hash: String,
    created_at: DateTime<Utc>,
}

/// Reads a page of log summaries and the chain head from one database snapshot.
///
/// Entries start at `from_seq` inclusive and continue in ascending order up
/// to `limit`. The head is available even if the requested page is empty.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn log_page(
    pool: &PgPool,
    from_seq: i64,
    limit: i64,
) -> Result<(Vec<LogEntryView>, Option<LogHead>), Error> {
    // The head marker is independent of ordering. PostgreSQL can merge the
    // bounded index scans when only the sequence controls the output order.
    let rows = sqlx::query_as::<_, LogPageRow>(
        "(SELECT true AS is_head, seq, kind, summary, prev_hash, entry_hash, created_at
          FROM publish_log ORDER BY seq DESC LIMIT 1)
         UNION ALL
         (SELECT false AS is_head, seq, kind, summary, prev_hash, entry_hash, created_at
          FROM publish_log WHERE seq >= $1 ORDER BY seq ASC LIMIT $2)
         ORDER BY seq ASC",
    )
    .bind(from_seq)
    .bind(limit)
    .fetch_all(pool)
    .await
    .map_err(|error| sql_error("cannot read the log", error))?;

    let mut head = None;
    let mut entries = Vec::with_capacity(rows.len().saturating_sub(1));
    for row in rows {
        if row.is_head {
            head = Some(LogHead {
                seq: row.seq,
                entry_hash: row.entry_hash,
                created_at: row.created_at,
            });
        } else {
            entries.push(LogEntryView {
                seq: row.seq,
                kind: row.kind,
                summary: row.summary,
                hash: row.entry_hash,
                prev: row.prev_hash,
                at: row.created_at.to_rfc3339(),
            });
        }
    }
    Ok((entries, head))
}

// --------------------------------------------------------------------- stats

/// The counts the front page shows.
///
/// # Errors
///
/// `E_DB` when the query fails.
pub async fn stats(pool: &PgPool) -> Result<SiteStats, Error> {
    let row: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
            (SELECT count(*) FROM packages),
            (SELECT count(*) FROM versions),
            (SELECT COALESCE(SUM(downloads), 0)::bigint FROM versions),
            (SELECT count(*) FROM publishers WHERE kind <> 'github-org')",
    )
    .fetch_one(pool)
    .await
    .map_err(|error| sql_error("cannot read the statistics", error))?;
    Ok(SiteStats {
        packages: row.0,
        versions: row.1,
        downloads: row.2,
        publishers: row.3,
    })
}

/// Escapes the wildcards a user may type into a search box.
#[allow(
    clippy::single_call_fn,
    reason = "SQL LIKE wildcard escaping is tested independently of database search"
)]
fn escape_like(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(character);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_wildcards_are_escaped() {
        assert_eq!(escape_like("100%_a\\b"), "100\\%\\_a\\\\b");
        assert_eq!(escape_like("plain"), "plain");
    }
}
