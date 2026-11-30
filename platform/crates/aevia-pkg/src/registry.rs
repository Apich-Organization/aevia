//! The dependency commands: `index`, `add`, `update`, `vendor`/`fetch`, `tree`
//! and `lock`.
//!
//! # The cache they share with the toolchain
//!
//! ```text
//! <cache>/index/<owner>/<name>                sparse-index text, exactly as served
//! <cache>/src/<owner>/<name>/<version>/       unpacked, verified package
//! <cache>/src/<owner>/<name>/<version>/.aevia-pkg-checksum
//! ```
//!
//! `<cache>` is `--cache`, else `$AEVIA_REGISTRY_DIR`, else `.aevia/registry`
//! beside the `aevia.toml` found from the current directory. `aevia` (the
//! toolchain) reads these files and never the network: it resolves from the
//! index files and builds from the unpacked sources, refusing a source whose
//! marker does not carry the checksum the index records. This client is the
//! only thing that writes them.
//!
//! # Resolution
//!
//! Resolution is `aevia-resolve`, the crate the toolchain links, so a version
//! chosen here is the version `aevia update` chooses. The resolver is
//! synchronous; fetching is not. Each resolution retains the parsed index of
//! every package it reads. When the resolver needs a missing index, the client
//! downloads and validates it (unless `--offline`), atomically writes the
//! original text, and adds the parsed records to the current view. A refresh
//! replaces both copies before resolving again.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::path::PathBuf;

use aevia_registry_core::PackageId;
use aevia_registry_core::manifest::PackageManifest;
use aevia_registry_core::tarball;
use aevia_registry_core::vm::human_bytes;
use aevia_resolve::Dependency;
use aevia_resolve::Index;
use aevia_resolve::IndexError;
use aevia_resolve::IndexErrorKind;
use aevia_resolve::Node;
use aevia_resolve::Options;
use aevia_resolve::Resolution;
use aevia_resolve::ResolveError;
use aevia_resolve::Root;
use aevia_resolve::SparseIndex;
use aevia_resolve::SparseRecord;
use aevia_resolve::Summary;
use aevia_resolve::Version;
use aevia_resolve::VersionReq;

use crate::App;
use crate::error::CliError;
use crate::fetch;
use crate::package;

/// The file that records which archive was unpacked into a source directory.
pub const MARKER: &str = ".aevia-pkg-checksum";

/// The most index files one command will download.
const MAX_FETCHES: usize = 1024;

/// The cache directory.
#[derive(Clone, Debug)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    /// Opens the cache at `explicit`, else `$AEVIA_REGISTRY_DIR`, else
    /// `.aevia/registry` next to the package found from `start`.
    #[must_use]
    #[allow(
        clippy::single_call_fn,
        reason = "cache location follows explicit, environment and workspace precedence"
    )]
    pub fn locate(
        explicit: Option<&Path>,
        start: &Path,
    ) -> Self {
        if let Some(root) = explicit {
            return Self {
                root: root.to_path_buf(),
            };
        }
        if let Some(shared) = std::env::var_os("AEVIA_REGISTRY_DIR")
            && !shared.is_empty()
        {
            return Self {
                root: PathBuf::from(shared),
            };
        }
        let base = package::find_root(start).unwrap_or_else(|| start.to_path_buf());
        Self {
            root: base.join(".aevia").join("registry"),
        }
    }

    /// The cache root.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn parts(
        &self,
        base: &str,
        id: &PackageId,
    ) -> PathBuf {
        self.root.join(base).join(id.owner()).join(id.name_key())
    }

    /// Where the index text of a package is kept.
    #[must_use]
    pub fn index_file(
        &self,
        id: &PackageId,
    ) -> PathBuf {
        self.parts("index", id)
    }

    /// Where a version is unpacked.
    #[must_use]
    pub fn source_dir(
        &self,
        id: &PackageId,
        version: &Version,
    ) -> PathBuf {
        self.parts("src", id).join(version.to_string())
    }

    /// Stores the index text of a package, replacing any older copy.
    ///
    /// # Errors
    ///
    /// A filesystem failure.
    pub fn write_index(
        &self,
        id: &PackageId,
        text: &str,
    ) -> Result<(), CliError> {
        let path = self.index_file(id);
        write_atomically(&path, text.as_bytes())
    }

    /// The cached index text, if any.
    #[must_use]
    pub fn read_index(
        &self,
        id: &PackageId,
    ) -> Option<String> {
        std::fs::read_to_string(self.index_file(id)).ok()
    }

    /// The packages whose index is cached, sorted.
    #[must_use]
    pub fn cached_packages(&self) -> Vec<PackageId> {
        let mut out = Vec::new();
        let Ok(owners) = std::fs::read_dir(self.root.join("index")) else {
            return out;
        };
        for owner in owners.flatten() {
            let Ok(names) = std::fs::read_dir(owner.path()) else {
                continue;
            };
            for name in names.flatten() {
                let key = format!(
                    "{}/{}",
                    owner.file_name().to_string_lossy(),
                    name.file_name().to_string_lossy()
                );
                if let Ok(id) = key.parse::<PackageId>() {
                    out.push(id);
                }
            }
        }
        out.sort();
        out
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "index replacement must expose old or complete new contents to readers"
)]
fn write_atomically(
    path: &Path,
    bytes: &[u8],
) -> Result<(), CliError> {
    let parent = path.parent().ok_or_else(|| {
        CliError::new(format!(
            "the cache path `{}` has no directory",
            path.display()
        ))
    })?;
    std::fs::create_dir_all(parent)
        .map_err(|error| CliError::new(format!("cannot create `{}`: {error}", parent.display())))?;
    // Each writer gets its own staging file in the destination directory.
    let staging = tempfile::Builder::new();
    #[cfg(unix)]
    let staging = {
        use std::os::unix::fs::PermissionsExt as _;
        // Match normal index file creation, including the user's umask.
        let mut staging = staging;
        staging.permissions(std::fs::Permissions::from_mode(0o666));
        staging
    };
    let mut temporary = staging
        .tempfile_in(parent)
        .map_err(|error| CliError::new(format!("cannot stage `{}`: {error}", path.display())))?;
    temporary.write_all(bytes).map_err(|error| {
        CliError::new(format!(
            "cannot write `{}`: {error}",
            temporary.path().display()
        ))
    })?;
    // Close the writer before publishing, so another Windows writer can
    // replace this index as soon as the move completes.
    let staged = temporary.into_temp_path();
    #[cfg(windows)]
    let result = persist_index(staged, path, std::thread::sleep);
    #[cfg(not(windows))]
    let result = staged.persist(path);
    result.map_err(|error| {
        CliError::new(format!("cannot move `{}`: {}", path.display(), error.error))
    })
}

#[cfg(windows)]
#[allow(
    clippy::single_call_fn,
    reason = "Windows replacement retries retain the same temporary file"
)]
fn persist_index(
    mut staged: tempfile::TempPath,
    path: &Path,
    mut wait: impl FnMut(std::time::Duration),
) -> Result<(), tempfile::PathPersistError> {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    for delay_ms in [1, 2, 4, 8, 16, 32, 64, 128] {
        match staged.persist(path) {
            | Ok(()) => return Ok(()),
            | Err(error)
                if matches!(
                    error.error.raw_os_error(),
                    Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
                ) =>
            {
                // MoveFileEx may encounter a reader or another replacement.
                // Keep the existing index available and retry the same move.
                staged = error.path;
                wait(std::time::Duration::from_millis(delay_ms));
            },
            | Err(error) => return Err(error),
        }
    }
    staged.persist(path)
}

/// An [`Index`] over the cache directory.
pub struct CacheIndex<'a> {
    cache: &'a Cache,
    loaded: std::cell::RefCell<SparseIndex>,
}

impl<'a> CacheIndex<'a> {
    /// A view of the cache for one resolution and its fetch rounds.
    #[must_use]
    #[allow(
        clippy::single_call_fn,
        reason = "parse cache entries on demand for one resolution"
    )]
    pub fn new(cache: &'a Cache) -> Self {
        Self {
            cache,
            loaded: std::cell::RefCell::new(SparseIndex::new()),
        }
    }

    /// The loaded records, for checksums after a resolution.
    #[must_use]
    pub fn record(
        &self,
        package: &str,
        version: &Version,
    ) -> Option<SparseRecord> {
        self.loaded.borrow().record(package, version).cloned()
    }

    fn replace_records(
        &self,
        package: &str,
        records: Vec<SparseRecord>,
    ) {
        self.loaded.borrow_mut().insert_records(package, records);
    }
}

impl Index for CacheIndex<'_> {
    fn summaries(
        &self,
        package: &str,
    ) -> Result<Vec<Summary>, IndexError> {
        if self.loaded.borrow().records(package).is_none() {
            let id = package
                .parse::<PackageId>()
                .map_err(|_| IndexError::missing(package))?;
            let text = self.cache.read_index(&id).ok_or_else(|| {
                IndexError::unavailable(package, format!("the index of `{package}` is not cached"))
            })?;
            self.loaded
                .borrow_mut()
                .insert_text(package, &text)
                .map_err(|error| {
                    IndexError::unavailable(
                        package,
                        format!("the cached index of `{package}` is damaged: {error}"),
                    )
                })?;
        }
        self.loaded.borrow().summaries(package)
    }
}

/// Downloads the index of `id` into the cache and returns its validated records.
///
/// # Errors
///
/// Offline mode, the registry's error, or a filesystem failure.
pub async fn fetch_index(
    app: &App,
    cache: &Cache,
    id: &PackageId,
) -> Result<Vec<SparseRecord>, CliError> {
    if app.client.offline {
        return Err(
            CliError::new(format!("cannot fetch the index of `{id}` (offline)"))
                .with_next_step("run the command again without `--offline`"),
        );
    }
    let text = app.client.index_text(id.owner(), id.name()).await?;
    // Parse before storing, so a damaged response never replaces a good file.
    let records = aevia_resolve::sparse::parse_text(&text).map_err(|error| {
        CliError::new(format!(
            "the registry's index of `{id}` is damaged: {error}"
        ))
    })?;
    cache.write_index(id, &text)?;
    Ok(records)
}

/// What a resolution needs besides the requirements.
pub struct Plan<'a> {
    /// The cache to read and fill.
    pub cache: &'a Cache,
    /// No network: a package that is not cached is an error.
    pub offline: bool,
    /// Refresh each selected package once, including packages already in the cache.
    pub refresh: bool,
    /// Versions to prefer.
    pub locked: BTreeMap<String, BTreeSet<Version>>,
}

/// Resolves `dependencies` (label, package, requirement), fetching indexes as
/// the resolver asks for them.
///
/// # Errors
///
/// An unsatisfiable resolution, or an index that cannot be had.
pub async fn resolve_closure(
    app: &App,
    plan: &Plan<'_>,
    dependencies: Vec<Dependency>,
) -> Result<(Resolution, BTreeMap<String, SparseRecord>), CliError> {
    let roots = [Root {
        id: "this package".to_string(),
        dependencies,
    }];
    let options = Options {
        locked: plan.locked.clone(),
        ..Options::default()
    };
    let mut refreshed: BTreeSet<String> = BTreeSet::new();
    let mut fetches = 0;
    let index = CacheIndex::new(plan.cache);
    loop {
        match aevia_resolve::resolve(&roots, &index, &options) {
            | Ok(resolution) => {
                let mut stale = Vec::new();
                if plan.refresh && !plan.offline {
                    for chosen in &resolution.packages {
                        if refreshed.insert(chosen.package.clone()) {
                            stale.push(chosen.package.clone());
                        }
                    }
                }
                if stale.is_empty() {
                    let mut records = BTreeMap::new();
                    for chosen in &resolution.packages {
                        if let Some(record) = index.record(&chosen.package, &chosen.version) {
                            records
                                .insert(format!("{} {}", chosen.package, chosen.version), record);
                        }
                    }
                    return Ok((resolution, records));
                }
                reserve_index_fetches(&mut fetches, stale.len())?;
                for package in stale {
                    let id: PackageId = package.parse().map_err(CliError::from)?;
                    let records = fetch_index(app, plan.cache, &id).await?;
                    index.replace_records(&package, records);
                }
            },
            | Err(ResolveError::Index(error)) if error.kind == IndexErrorKind::Unavailable => {
                if plan.offline {
                    return Err(CliError::new(format!("{} (offline)", error.message))
                        .with_next_step("run the command again without `--offline`"));
                }
                reserve_index_fetches(&mut fetches, 1)?;
                let id: PackageId = error.package.parse().map_err(CliError::from)?;
                let records = fetch_index(app, plan.cache, &id).await?;
                index.replace_records(&error.package, records);
                refreshed.insert(error.package);
            },
            | Err(other) => {
                return Err(CliError::new(format!("E0606: {other}")));
            },
        }
    }
}

fn reserve_index_fetches(
    requested: &mut usize,
    additional: usize,
) -> Result<(), CliError> {
    let Some(total) = requested
        .checked_add(additional)
        .filter(|total| *total <= MAX_FETCHES)
    else {
        return Err(CliError::new(format!(
            "resolving the requirements needs more than {MAX_FETCHES} index requests"
        )));
    };
    *requested = total;
    Ok(())
}

/// The dependencies of `./aevia.toml` that name registry packages.
fn manifest_dependencies(manifest: &PackageManifest) -> Result<Vec<Dependency>, CliError> {
    manifest
        .dependencies
        .iter()
        .filter_map(|dependency| {
            let package = dependency.package.clone()?;
            let req = dependency.req.clone()?;
            Some((dependency.import.clone(), package, req))
        })
        .map(|(label, package, req)| {
            let req = VersionReq::parse(&req)
                .map_err(|error| CliError::new(format!("dependency `{label}`: {error}")))?;
            Ok(Dependency { label, package, req })
        })
        .collect()
}

/// The registry versions an `aevia.lock` names, as `(package, version,
/// checksum)`. A deliberately small reader: the lock is the toolchain's file,
/// and this client needs only the registry entries.
#[must_use]
pub fn lock_registry_entries(text: &str) -> BTreeSet<(String, String, String)> {
    let mut out = BTreeSet::new();
    let mut fields: BTreeMap<String, String> = BTreeMap::new();
    let mut flush = |fields: &mut BTreeMap<String, String>| {
        if fields
            .get("source")
            .is_some_and(|source| source.starts_with("registry+"))
            && let (Some(name), Some(version)) = (fields.get("name"), fields.get("version"))
        {
            out.insert((
                name.clone(),
                version.clone(),
                fields.get("checksum").cloned().unwrap_or_default(),
            ));
        }
        fields.clear();
    };
    for line in text.lines() {
        let line = line.trim();
        if line == "[[package]]" {
            flush(&mut fields);
        } else if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"');
            fields.insert(key.trim().to_string(), value.to_string());
        }
    }
    flush(&mut fields);
    out
}

fn locked_hints(lock_path: &Path) -> BTreeMap<String, BTreeSet<Version>> {
    let mut out: BTreeMap<String, BTreeSet<Version>> = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string(lock_path) {
        for (name, version, _) in lock_registry_entries(&text) {
            if let Ok(version) = Version::parse(&version) {
                out.entry(name).or_default().insert(version);
            }
        }
    }
    out
}

fn here() -> Result<PathBuf, CliError> {
    std::env::current_dir()
        .map_err(|error| CliError::new(format!("cannot read the current directory: {error}")))
}

/// Unpacks a verified version into the cache unless it is already there.
///
/// # Errors
///
/// A verification failure, a checksum that disagrees with the index, or a
/// filesystem failure.
pub async fn vendor_version(
    app: &App,
    cache: &Cache,
    id: &PackageId,
    version: &str,
    expected: &str,
    force: bool,
) -> Result<bool, CliError> {
    let parsed_version = package::registry_version(version)?;
    let cached_checksum = if app.client.offline && expected.is_empty() {
        let package = id.to_path();
        cache
            .read_index(id)
            .and_then(|text| aevia_resolve::sparse::parse_text(&text).ok())
            .and_then(|records| {
                records.into_iter().find(|record| {
                    record.name.eq_ignore_ascii_case(&package) && record.version == parsed_version
                })
            })
            .map(|record| record.checksum)
    } else {
        None
    };
    let expected = cached_checksum.as_deref().unwrap_or(expected);
    let dest = cache.source_dir(id, &parsed_version);
    if !force && cached_source(&dest, expected) {
        return Ok(false);
    }
    if app.client.offline {
        return Err(
            CliError::new(format!("cannot fetch `{id}@{version}` (offline)")).with_next_step(
                "vendor the locked dependencies while connected, then retry offline",
            ),
        );
    }
    let verified = fetch::verify(app, id, version).await?;
    if !expected.is_empty() && !verified.checksum.eq_ignore_ascii_case(expected) {
        return Err(CliError::new(format!(
            "`{id}@{version}` downloads as {}, but the index (and the lock) say {expected}",
            verified.checksum
        ))
        .with_next_step("the registry changed a published version; do not use it"));
    }
    let parent = dest
        .parent()
        .ok_or_else(|| CliError::new("the registry cache has no package parent"))?;
    std::fs::create_dir_all(parent).map_err(|error| {
        CliError::new(format!(
            "cannot create the package cache `{}`: {error}",
            parent.display()
        ))
    })?;
    let staging = tempfile::Builder::new()
        .prefix(".stage-")
        .tempdir_in(parent)
        .map_err(|error| CliError::new(format!("cannot stage the package: {error}")))?;
    let source = staging.path().join("source");
    let written = tarball::unpack(&verified.bytes, &source).map_err(CliError::from)?;
    std::fs::write(
        source.join(MARKER),
        format!(
            "{}\n{} {}\n",
            verified.checksum, verified.id, verified.version
        ),
    )
    .map_err(|error| CliError::new(format!("cannot record the checksum: {error}")))?;
    let writer = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(parent.join(".vendor.lock"))
        .map_err(|error| CliError::new(format!("cannot open the package cache lock: {error}")))?;
    writer
        .lock()
        .map_err(|error| CliError::new(format!("cannot lock the package cache: {error}")))?;
    if !force && cached_source(&dest, expected) {
        return Ok(false);
    }
    let previous = staging.path().join("previous");
    let have_previous = dest.exists();
    if have_previous {
        std::fs::rename(&dest, &previous).map_err(|error| {
            CliError::new(format!("cannot replace `{}`: {error}", dest.display()))
        })?;
    }
    if let Err(error) = std::fs::rename(&source, &dest) {
        if have_previous && let Err(restore) = std::fs::rename(&previous, &dest) {
            let preserved = staging.keep();
            return Err(CliError::new(format!(
                "cannot install `{}`: {error}. Previous files remain in `{}`: {restore}",
                dest.display(),
                preserved.display()
            )));
        }
        return Err(CliError::new(format!(
            "cannot install `{}`: {error}",
            dest.display()
        )));
    }
    if !app.quiet {
        println!(
            "vendored {} {} ({} files, {}), signed by {} {}",
            verified.id,
            verified.version,
            written.len(),
            human_bytes(verified.bytes.len() as u64),
            verified.key_kind,
            verified.fingerprint
        );
    }
    Ok(true)
}

fn cached_source(
    dest: &Path,
    expected: &str,
) -> bool {
    !expected.is_empty()
        && dest.join("aevia.toml").is_file()
        && std::fs::read_to_string(dest.join(MARKER)).is_ok_and(|marker| {
            marker
                .lines()
                .next()
                .is_some_and(|first| first.trim().eq_ignore_ascii_case(expected))
        })
}

#[allow(
    clippy::single_call_fn,
    reason = "vendoring verifies each locked package and reports download counts"
)]
async fn vendor_resolution(
    app: &App,
    cache: &Cache,
    resolution: &Resolution,
    records: &BTreeMap<String, aevia_resolve::SparseRecord>,
    force: bool,
) -> Result<usize, CliError> {
    let mut count = 0usize;
    for chosen in &resolution.packages {
        let id: PackageId = chosen.package.parse().map_err(CliError::from)?;
        let expected = records
            .get(&chosen.to_string())
            .map_or_default(|record| record.checksum.clone());
        if vendor_version(
            app,
            cache,
            &id,
            &chosen.version.to_string(),
            &expected,
            force,
        )
        .await?
        {
            count = count.saturating_add(1);
        }
    }
    Ok(count)
}

#[allow(
    clippy::single_call_fn,
    reason = "resolution output must remain consistent between CLI entry points"
)]
fn print_resolution(
    resolution: &Resolution,
    records: &BTreeMap<String, aevia_resolve::SparseRecord>,
    json: bool,
) {
    if json {
        let packages: Vec<serde_json::Value> = resolution
            .packages
            .iter()
            .map(|chosen| {
                serde_json::json!({
                    "package": chosen.package,
                    "version": chosen.version.to_string(),
                    "checksum": records.get(&chosen.to_string()).map(|r| r.checksum.clone()),
                })
            })
            .collect();
        println!("{}", serde_json::json!({ "packages": packages }));
        return;
    }
    for chosen in &resolution.packages {
        let checksum = records
            .get(&chosen.to_string())
            .map_or("?", |record| record.checksum.as_str());
        println!("{} {}  {checksum}", chosen.package, chosen.version);
    }
}

// ----------------------------------------------------------------- commands

/// `aevia-pkg index <owner/name>…`: download index files into the cache.
///
/// # Errors
///
/// The first download that fails.
#[allow(
    clippy::single_call_fn,
    reason = "the index command owns its offline cache and raw output behavior"
)]
pub async fn index_command(
    app: &App,
    cache: &Cache,
    targets: &[String],
) -> Result<(), CliError> {
    for target in targets {
        let (id, _) = package::parse_requirement_target(target)?;
        fetch_index(app, cache, &id).await?;
        if !app.quiet {
            println!("indexed {id} into `{}`", cache.index_file(&id).display());
        }
    }
    Ok(())
}

/// `aevia-pkg add owner/name[@requirement]`: resolve, download, verify and
/// vendor a package and its dependencies, then print the line for
/// `aevia.toml`.
///
/// # Errors
///
/// An unsatisfiable requirement, or a download that does not verify.
#[allow(
    clippy::single_call_fn,
    reason = "adding a dependency resolves, vendors and updates the applicable manifests"
)]
pub async fn add(
    app: &App,
    cache: &Cache,
    target: &str,
    alias: Option<&str>,
) -> Result<(), CliError> {
    let (id, requested) = package::parse_requirement_target(target)?;
    let label = alias.map_or_else(|| package::import_root(id.name()), str::to_string);
    let key = id.key();
    let plan = Plan {
        cache,
        offline: app.client.offline,
        refresh: false,
        locked: BTreeMap::new(),
    };
    // Without a requirement, ask for the newest release and write `^that`.
    let probe = requested.clone().unwrap_or_else(VersionReq::any);
    let (resolution, records) = resolve_closure(
        app,
        &plan,
        vec![Dependency {
            label: label.clone(),
            package: key.clone(),
            req: probe,
        }],
    )
    .await?;
    let chosen = resolution
        .packages
        .iter()
        .filter(|chosen| chosen.package == key)
        .map(|chosen| chosen.version.clone())
        .max()
        .ok_or_else(|| CliError::new(format!("nothing was chosen for `{id}`")))?;
    let written = requested.unwrap_or_else(|| VersionReq::caret(&chosen));
    let count = vendor_resolution(app, cache, &resolution, &records, false).await?;
    if !app.quiet {
        println!(
            "{} {} and {} other package(s) are in `{}` ({count} newly vendored)",
            id,
            chosen,
            resolution.packages.len().saturating_sub(1),
            cache.root().display()
        );
        println!();
        println!("add this to `aevia.toml`:");
        println!();
    }
    if aevia_resolve::official_package(&label) == key {
        println!("{label} = \"{written}\"");
    } else {
        println!("{label} = {{ package = \"{key}\", version = \"{written}\" }}");
    }
    Ok(())
}

/// `aevia-pkg vendor` / `fetch`: make the cache hold everything `aevia.lock`
/// names (or the listed `owner/name@version` targets), verified.
///
/// # Errors
///
/// A missing lock, or a download that does not verify.
#[allow(
    clippy::single_call_fn,
    reason = "vendor has an independent command contract for targets and lockfiles"
)]
pub async fn vendor(
    app: &App,
    cache: &Cache,
    targets: &[String],
    force: bool,
) -> Result<(), CliError> {
    let wanted = if targets.is_empty() {
        let root = package::find_root(&here()?).ok_or_else(|| {
            CliError::new("no `aevia.toml` in the current directory or any parent")
                .with_next_step("run inside a package, or name `owner/name@version` targets")
        })?;
        let lock = root.join("aevia.lock");
        let text = std::fs::read_to_string(&lock).map_err(|error| {
            CliError::new(format!("cannot read `{}`: {error}", lock.display()))
                .with_next_step("run `aevia update` to write it")
        })?;
        lock_registry_entries(&text)
    } else {
        targets
            .iter()
            .map(|target| {
                let (id, version) = package::parse_target(target)?;
                let version = version.ok_or_else(|| {
                    CliError::usage(format!("`{target}` names no version; write `{id}@1.2.3`"))
                })?;
                Ok((id.key(), version, String::new()))
            })
            .collect::<Result<_, CliError>>()?
    };
    let mut vendored = 0usize;
    for (name, version, checksum) in &wanted {
        let id: PackageId = name.parse().map_err(CliError::from)?;
        if vendor_version(app, cache, &id, version, checksum, force).await? {
            vendored = vendored.saturating_add(1);
        }
        // The index too, so the toolchain can resolve offline afterwards.
        if cache.read_index(&id).is_none() && !app.client.offline {
            fetch_index(app, cache, &id).await?;
        }
    }
    if !app.quiet {
        println!(
            "{} package(s) verified in `{}` ({vendored} downloaded)",
            wanted.len(),
            cache.root().display()
        );
    }
    Ok(())
}

/// `aevia-pkg update [owner/name…]`: refresh cached indexes and report which
/// versions are new.
///
/// # Errors
///
/// A download failure.
#[allow(
    clippy::single_call_fn,
    reason = "the update command refreshes and compares available versions"
)]
pub async fn update(
    app: &App,
    cache: &Cache,
    targets: &[String],
) -> Result<(), CliError> {
    let ids: Vec<PackageId> = if targets.is_empty() {
        cache.cached_packages()
    } else {
        targets
            .iter()
            .map(|target| package::parse_requirement_target(target).map(|(id, _)| id))
            .collect::<Result<_, _>>()?
    };
    if ids.is_empty() {
        println!("nothing is cached in `{}`", cache.root().display());
        return Ok(());
    }
    let versions_of = |records: Vec<SparseRecord>| -> BTreeSet<String> {
        records
            .into_iter()
            .map(|record| {
                format!(
                    "{}{}",
                    record.version,
                    if record.yanked {
                        " (yanked)"
                    } else {
                        ""
                    }
                )
            })
            .collect()
    };
    for id in ids {
        let before = cache
            .read_index(&id)
            .and_then(|text| aevia_resolve::sparse::parse_text(&text).ok())
            .map_or_default(versions_of);
        let after = versions_of(fetch_index(app, cache, &id).await?);
        let added: Vec<&String> = after.difference(&before).collect();
        if added.is_empty() {
            println!("{id}: up to date");
        } else {
            println!(
                "{id}: {}",
                added
                    .iter()
                    .map(|v| format!("+{v}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
    }
    Ok(())
}

fn load_package(start: &Path) -> Result<(PathBuf, PackageManifest), CliError> {
    let package = package::load_from(start)?;
    Ok((package.root, package.manifest))
}

/// `aevia-pkg tree`: the registry dependency tree of `./aevia.toml`.
///
/// # Errors
///
/// An unsatisfiable manifest.
#[allow(
    clippy::single_call_fn,
    reason = "dependency tree generation resolves the package before choosing an output format"
)]
pub async fn tree(
    app: &App,
    cache: &Cache,
) -> Result<(), CliError> {
    let (root, manifest) = load_package(&here()?)?;
    let dependencies = manifest_dependencies(&manifest)?;
    let plan = Plan {
        cache,
        offline: app.client.offline,
        refresh: false,
        locked: locked_hints(&root.join("aevia.lock")),
    };
    let (resolution, _) = resolve_closure(app, &plan, dependencies).await?;
    print!(
        "{}",
        render_tree(&manifest.name, &manifest.version, &resolution)
    );
    Ok(())
}

/// Renders a resolution as a tree under the root package; a package reached
/// twice is expanded once and marked `(*)` afterwards.
#[must_use]
#[allow(
    clippy::single_call_fn,
    reason = "dependency tree rendering handles ordering and repeated edges separately"
)]
pub fn render_tree(
    name: &str,
    version: &str,
    resolution: &Resolution,
) -> String {
    fn walk(
        resolution: &Resolution,
        node: &Node,
        prefix: &str,
        seen: &mut BTreeSet<String>,
        out: &mut String,
    ) {
        let mut edges = resolution.edges_from(node);
        edges.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.to.cmp(&b.to)));
        for (position, edge) in edges.iter().enumerate() {
            let last = position == edges.len().saturating_sub(1);
            let target = Node::Package(edge.to.clone());
            let has_children = !resolution.edges_from(&target).is_empty();
            let repeated = !seen.insert(edge.to.to_string());
            let _ = writeln!(
                out,
                "{prefix}{}{} {} {}{}",
                if last {
                    "└── "
                } else {
                    "├── "
                },
                edge.label,
                edge.to.package,
                edge.to.version,
                if repeated && has_children {
                    " (*)"
                } else {
                    ""
                }
            );
            if !repeated {
                let next = format!("{prefix}{}", if last { "    " } else { "│   " });
                walk(resolution, &target, &next, seen, out);
            }
        }
    }
    let mut out = format!("{name} {version}\n");
    let mut seen = BTreeSet::new();
    walk(
        resolution,
        &Node::Root("this package".to_string()),
        "",
        &mut seen,
        &mut out,
    );
    out
}

/// `aevia-pkg lock [--check]`: print the registry versions `aevia.toml`
/// resolves to; with `--check`, fail when `aevia.lock` names something else.
///
/// # Errors
///
/// An unsatisfiable manifest, or (with `--check`) a lock that has drifted.
#[allow(
    clippy::single_call_fn,
    reason = "the lock command supports both reporting and checking a resolution"
)]
pub async fn lock(
    app: &App,
    cache: &Cache,
    check: bool,
) -> Result<(), CliError> {
    let (root, manifest) = load_package(&here()?)?;
    let dependencies = manifest_dependencies(&manifest)?;
    let lock_path = root.join("aevia.lock");
    let plan = Plan {
        cache,
        offline: app.client.offline,
        refresh: false,
        // Checking against the lock means resolving the way the toolchain
        // does when it has a lock: preferring what it names.
        locked: locked_hints(&lock_path),
    };
    let (resolution, records) = resolve_closure(app, &plan, dependencies).await?;
    if !check {
        print_resolution(&resolution, &records, app.json);
        return Ok(());
    }
    let expected: BTreeSet<(String, String, String)> = resolution
        .packages
        .iter()
        .map(|chosen| {
            (
                chosen.package.clone(),
                chosen.version.to_string(),
                records
                    .get(&chosen.to_string())
                    .map_or_default(|record| record.checksum.clone()),
            )
        })
        .collect();
    let text = std::fs::read_to_string(&lock_path).map_err(|error| {
        CliError::new(format!("cannot read `{}`: {error}", lock_path.display()))
            .with_next_step("run `aevia update`")
    })?;
    let held = lock_registry_entries(&text);
    let problems = lock_drift(&expected, &held);
    if problems.is_empty() {
        println!(
            "aevia.lock matches the registry ({} package(s))",
            expected.len()
        );
        Ok(())
    } else {
        Err(CliError::new(format!(
            "aevia.lock does not match the registry index:\n  {}",
            problems.join("\n  ")
        ))
        .with_next_step("run `aevia update`; a changed checksum for a locked version means the registry rewrote it"))
    }
}

/// Differences between the packages a resolution wants and the lock's.
#[must_use]
#[allow(
    clippy::single_call_fn,
    reason = "lock comparison reports additions, removals and checksum changes independently"
)]
pub fn lock_drift(
    expected: &BTreeSet<(String, String, String)>,
    held: &BTreeSet<(String, String, String)>,
) -> Vec<String> {
    let mut problems = Vec::new();
    for (name, version, checksum) in expected {
        match held
            .iter()
            .find(|(held_name, held_version, _)| held_name == name && held_version == version)
        {
            | None => problems.push(format!("missing from the lock: {name} {version}")),
            | Some((_, _, held_checksum)) if held_checksum != checksum => {
                problems.push(format!(
                    "{name} {version}: the lock says {held_checksum}, the index says {checksum}"
                ));
            },
            | Some(_) => {},
        }
    }
    for (name, version, _) in held {
        if !expected.iter().any(|(n, v, _)| n == name && v == version) {
            problems.push(format!("in the lock but not required: {name} {version}"));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCK: &str = "version = 1\n\n[[package]]\nname = \"app\"\nversion = \"0.1.0\"\nimport = \"App\"\nsource = \"root\"\n\n[[package]]\nname = \"apich/plot\"\nversion = \"2.1.0\"\nimport = \"Plot\"\nsource = \"registry+aevia\"\nchecksum = \"sha256:aa\"\n\n[[package]]\nname = \"dep\"\nversion = \"0.2.0\"\nimport = \"Dep\"\nsource = \"path+../dep\"\nhash = \"fnv1a64:00\"\n\n[[package]]\nname = \"apich/units\"\nversion = \"1.2.0\"\nimport = \"Units\"\nsource = \"registry+aevia\"\nchecksum = \"sha256:bb\"\n";

    #[tokio::test]
    async fn offline_commands_read_verified_cached_versions_and_refuse_missing_data() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::locate(Some(dir.path()), dir.path());
        let app = App {
            client: crate::api::Client::new("http://127.0.0.1:1", true).unwrap(),
            config: crate::config::Config::default(),
            home: dir.path().to_path_buf(),
            json: false,
            quiet: true,
            cache: None,
        };
        let targets = ["apich/plot".to_string()];
        let index_error = index_command(&app, &cache, &targets).await.unwrap_err();
        let update_error = update(&app, &cache, &targets).await.unwrap_err();
        assert!(index_error.message.contains("offline"));
        assert_eq!(index_error, update_error);
        let id = "apich/plot".parse().unwrap();
        assert!(
            vendor_version(&app, &cache, &id, "unversioned", "sha256:aa", false)
                .await
                .unwrap_err()
                .message
                .contains("E_VERSION")
        );
        assert!(
            vendor_version(&app, &cache, &id, "1.0.0", "sha256:aa", false)
                .await
                .unwrap_err()
                .message
                .contains("offline")
        );
        assert!(
            app.client
                .download("apich", "plot", "1.0.0")
                .await
                .unwrap_err()
                .message
                .contains("offline")
        );
        cache
            .write_index(&id, &line("apich/plot", "1.0.0", ""))
            .unwrap();
        let dest = cache.source_dir(&id, &Version::parse("1.0.0").unwrap());
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("aevia.toml"), "").unwrap();
        std::fs::write(dest.join(MARKER), format!("sha256:{}", "0".repeat(64))).unwrap();
        assert!(
            !vendor_version(&app, &cache, &id, "1.0.0", "", false)
                .await
                .unwrap()
        );
    }

    #[test]
    fn index_refresh_batches_obey_the_same_fetch_budget() {
        let mut requested = 0;
        assert!(reserve_index_fetches(&mut requested, MAX_FETCHES).is_ok());
        assert!(reserve_index_fetches(&mut requested, 1).is_err());
        assert!(reserve_index_fetches(&mut requested, usize::MAX).is_err());
        assert_eq!(requested, MAX_FETCHES);
    }

    #[test]
    fn only_registry_entries_are_read_from_a_lock() {
        let entries = lock_registry_entries(LOCK);
        let names: Vec<&str> = entries.iter().map(|(n, _, _)| n.as_str()).collect();
        assert_eq!(names, ["apich/plot", "apich/units"]);
        assert!(entries.contains(&(
            "apich/units".to_string(),
            "1.2.0".to_string(),
            "sha256:bb".to_string()
        )));
    }

    #[test]
    fn drift_is_reported_in_both_directions() {
        let held = lock_registry_entries(LOCK);
        assert!(lock_drift(&held, &held).is_empty());
        let mut expected = held.clone();
        expected.remove(&(
            "apich/units".to_string(),
            "1.2.0".to_string(),
            "sha256:bb".to_string(),
        ));
        expected.insert((
            "apich/units".to_string(),
            "1.3.0".to_string(),
            "sha256:cc".to_string(),
        ));
        expected.insert((
            "apich/plot".to_string(),
            "2.1.0".to_string(),
            "sha256:zz".to_string(),
        ));
        expected.remove(&(
            "apich/plot".to_string(),
            "2.1.0".to_string(),
            "sha256:aa".to_string(),
        ));
        let problems = lock_drift(&expected, &held);
        assert!(
            problems
                .iter()
                .any(|p| p.contains("missing from the lock: apich/units 1.3.0"))
        );
        assert!(
            problems
                .iter()
                .any(|p| p.contains("apich/plot 2.1.0") && p.contains("sha256:zz"))
        );
        assert!(
            problems
                .iter()
                .any(|p| p.contains("not required: apich/units 1.2.0"))
        );
    }

    fn line(
        name: &str,
        version: &str,
        deps: &str,
    ) -> String {
        format!(
            "{{\"name\":\"{name}\",\"vers\":\"{version}\",\"deps\":[{deps}],\"cksum\":\"sha256:{}\"}}\n",
            "0".repeat(64)
        )
    }

    #[test]
    fn a_cache_index_resolves_offline_and_reports_what_it_lacks() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache {
            root: dir.path().to_path_buf(),
        };
        let plot: PackageId = "apich/plot".parse().unwrap();
        let units: PackageId = "apich/units".parse().unwrap();
        cache
            .write_index(
                &plot,
                &(line(
                    "apich/plot",
                    "1.0.0",
                    "{\"package\":\"apich/units\",\"req\":\"^1\"}",
                ) + &line(
                    "apich/plot",
                    "1.1.0",
                    "{\"package\":\"apich/units\",\"req\":\"^1.2\"}",
                )),
            )
            .unwrap();
        let roots = [Root {
            id: "this package".to_string(),
            dependencies: vec![Dependency::new(
                "apich/plot",
                VersionReq::parse("^1").unwrap(),
            )],
        }];
        let index = CacheIndex::new(&cache);
        let error =
            aevia_resolve::resolve(&roots, &index, &Options::default()).expect_err("units missing");
        assert_eq!(error.unavailable_package(), Some("apich/units"));
        // Loaded Plot records stay stable for this resolution. A later
        // command sees the file written by a concurrent process.
        cache
            .write_index(&plot, &line("apich/plot", "2.0.0", ""))
            .unwrap();
        let text = line("apich/units", "1.0.0", "") + &line("apich/units", "1.2.0", "");
        let records = aevia_resolve::sparse::parse_text(&text).unwrap();
        cache.write_index(&units, &text).unwrap();
        index.replace_records(&units.key(), records);
        let resolution =
            aevia_resolve::resolve(&roots, &index, &Options::default()).expect("resolves");
        let tree = render_tree("app", "0.1.0", &resolution);
        assert!(tree.contains("apich/plot apich/plot 1.1.0"), "{tree}");
        assert!(tree.contains("Units apich/units 1.2.0"), "{tree}");
        assert_eq!(cache.cached_packages().len(), 2);
        let fresh = CacheIndex::new(&cache);
        assert!(aevia_resolve::resolve(&roots, &fresh, &Options::default()).is_err());
    }

    #[test]
    fn refreshing_an_index_replaces_the_previously_parsed_records() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache {
            root: dir.path().to_path_buf(),
        };
        let id: PackageId = "apich/plot".parse().unwrap();
        cache
            .write_index(&id, &line("apich/plot", "1.0.0", ""))
            .unwrap();
        let index = CacheIndex::new(&cache);
        let version = Version::parse("1.0.0").unwrap();
        assert!(!index.summaries(&id.key()).unwrap().is_empty());
        assert!(index.record(&id.key(), &version).is_some());
        let revised = line("apich/plot", "1.1.0", "");
        let records = aevia_resolve::sparse::parse_text(&revised).unwrap();
        cache.write_index(&id, &revised).unwrap();
        index.replace_records(&id.key(), records);
        assert!(index.record(&id.key(), &version).is_none());
        assert!(
            index
                .record(&id.key(), &Version::parse("1.1.0").unwrap())
                .is_some()
        );
    }

    #[test]
    fn concurrent_cache_writers_leave_one_complete_index() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache {
            root: dir.path().to_path_buf(),
        };
        let id: PackageId = "apich/plot".parse().unwrap();
        let bodies: Vec<_> = (0..4)
            .map(|i| line("apich/plot", &format!("1.0.{i}"), "").repeat(1000))
            .collect();
        cache
            .write_index(&id, &line("apich/plot", "0.9.0", ""))
            .unwrap();
        for _ in 0..8 {
            let start = std::sync::Barrier::new(bodies.len());
            std::thread::scope(|scope| {
                for body in &bodies {
                    let (cache, id, start) = (&cache, &id, &start);
                    scope.spawn(move || {
                        start.wait();
                        cache.write_index(id, body).unwrap();
                    });
                }
            });
            assert!(bodies.contains(&cache.read_index(&id).unwrap()));
        }
        let path = cache.index_file(&id);
        let entries = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(entries, [path]);
        assert_eq!(cache.cached_packages(), [id]);
    }

    #[cfg(windows)]
    #[test]
    fn index_replacement_retries_without_removing_the_previous_destination() {
        use std::os::windows::fs::OpenOptionsExt as _;

        let directory = tempfile::tempdir().unwrap();
        let destination = directory.path().join("index");
        std::fs::write(&destination, b"previous").unwrap();
        let mut reader = Some(
            std::fs::File::options()
                .read(true)
                // Allow reads and writes, while denying deletion/replacement.
                .share_mode(0x01 | 0x02)
                .open(&destination)
                .unwrap(),
        );
        let mut temporary = tempfile::NamedTempFile::new_in(directory.path()).unwrap();
        temporary.write_all(b"replacement").unwrap();
        let staging = temporary.path().to_path_buf();
        let mut waits = Vec::new();
        persist_index(temporary.into_temp_path(), &destination, |delay| {
            assert_eq!(std::fs::read(&destination).unwrap(), b"previous");
            assert_eq!(std::fs::read(&staging).unwrap(), b"replacement");
            assert!(reader.take().is_some());
            waits.push(delay);
        })
        .unwrap();
        assert_eq!(waits, [std::time::Duration::from_millis(1)]);
        assert_eq!(std::fs::read(&destination).unwrap(), b"replacement");
        assert!(!staging.exists());
    }

    #[test]
    fn a_tree_marks_a_repeated_subtree() {
        let mut index = aevia_resolve::MemoryIndex::new();
        index
            .add("o/a", "1.0.0", &[("o/c", "^1")])
            .add("o/b", "1.0.0", &[("o/c", "^1")])
            .add("o/c", "1.0.0", &[("o/d", "^1")])
            .add("o/d", "1.0.0", &[]);
        let roots = [Root {
            id: "this package".to_string(),
            dependencies: vec![
                Dependency::new("o/a", VersionReq::parse("^1").unwrap()),
                Dependency::new("o/b", VersionReq::parse("^1").unwrap()),
            ],
        }];
        let resolution = aevia_resolve::resolve(&roots, &index, &Options::default()).unwrap();
        let tree = render_tree("app", "0.1.0", &resolution);
        assert_eq!(tree.matches("o/d 1.0.0").count(), 1, "{tree}");
        assert!(tree.contains("(*)"), "{tree}");
    }
}
