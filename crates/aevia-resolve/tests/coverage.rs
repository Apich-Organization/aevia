//! Additional coverage for `aevia-resolve` public APIs and edge cases.

use aevia_resolve::Dependency;
use aevia_resolve::Index;
use aevia_resolve::IndexError;
use aevia_resolve::IndexErrorKind;
use aevia_resolve::MemoryIndex;
use aevia_resolve::OFFICIAL_SCOPE;
use aevia_resolve::Options;
use aevia_resolve::ResolveError;
use aevia_resolve::Root;
use aevia_resolve::SparseIndex;
use aevia_resolve::Version;
use aevia_resolve::VersionReq;
use aevia_resolve::canonical_package;
use aevia_resolve::default_import;
use aevia_resolve::official_package;
use aevia_resolve::resolve;

#[test]
fn package_names_and_default_imports_cover_acronyms_orcid_and_delimiters() {
    assert_eq!(OFFICIAL_SCOPE, "aevia");
    assert_eq!(official_package("FFT"), "aevia/f_f_t");
    assert_eq!(official_package("linalg"), "aevia/linalg");
    assert_eq!(official_package(""), "aevia/");

    // Trimming, max-length (64) name, valid ORCID vs non-ORCID 19-char owner.
    assert_eq!(
        canonical_package("  ApIch/Units-Extra_2  ").as_deref(),
        Some("apich/units-extra_2")
    );
    assert_eq!(
        canonical_package("0000-0002-1825-0097/lin").as_deref(),
        Some("0000-0002-1825-0097/lin")
    );
    assert_eq!(
        canonical_package("0000-0002-1825-009y/lin").as_deref(),
        Some("0000-0002-1825-009y/lin")
    );
    let max_name = "a".repeat(64);
    assert_eq!(
        canonical_package(&format!("Owner/{max_name}")).as_deref(),
        Some(format!("owner/{max_name}").as_str())
    );

    // Delimiter normalization in default_import.
    assert_eq!(default_import("o/_a--b_"), "AB");
    assert_eq!(default_import("o/---"), "---");
    assert_eq!(default_import("single"), "Single");
}

#[test]
fn memory_index_tracks_sorted_packages_yanked_flags_and_errors() {
    let mut index = MemoryIndex::new();
    index
        .add("o/zebra", "1.0.0", &[])
        .add_yanked("o/alpha", "2.0.0", &[("o/zebra", "^1.0")]);

    let keys: Vec<&str> = index.packages().collect();
    assert_eq!(keys, ["o/alpha", "o/zebra"]);

    let alpha = index.summaries("o/alpha").expect("o/alpha exists");
    assert_eq!(alpha.len(), 1);
    assert!(alpha[0].yanked);
    assert_eq!(alpha[0].dependencies[0].label, "o/zebra");

    let missing = index.summaries("o/missing").expect_err("missing package");
    assert_eq!(missing.kind, IndexErrorKind::Missing);
    assert_eq!(missing.package, "o/missing");
    assert!(missing.to_string().contains("o/missing"));

    let unavail = IndexError::unavailable("o/offline", "network timeout");
    assert_eq!(unavail.kind, IndexErrorKind::Unavailable);
    assert_eq!(unavail.to_string(), "network timeout");

    // Malformed version does not insert package.
    assert!(index.try_add("o/bad", "1.2", &[], false).is_err());
    assert!(index.summaries("o/bad").is_err());
}

#[test]
fn version_ordering_prereleases_and_build_metadata() {
    let v_pre_num = Version::parse("1.0.0-2").unwrap();
    let v_pre_num10 = Version::parse("1.0.0-10").unwrap();
    let v_pre_alpha = Version::parse("1.0.0-alpha").unwrap();
    let v_rel_a = Version::parse("1.0.0+build.1").unwrap();
    let v_rel_b = Version::parse("1.0.0+build.2").unwrap();

    assert!(v_pre_num < v_pre_num10);
    assert!(v_pre_num10 < v_pre_alpha);
    assert!(v_pre_alpha < v_rel_a);
    // Build metadata does not affect SemVer precedence, though Ord breaks ties to agree with Eq.
    assert_eq!(v_rel_a.cmp_precedence(&v_rel_b), std::cmp::Ordering::Equal);
    assert!(v_rel_a < v_rel_b);

    for bad in [
        "01.0.0",
        "1.02.0",
        "1.0.0-",
        "1.0.0+",
        "1.0.0-01",
        "1.0.0-a..b",
    ] {
        assert!(Version::parse(bad).is_err(), "expected error for `{bad}`");
    }
}

#[test]
fn version_req_zero_major_caret_tilde_exact_and_wildcards() {
    let caret_zero_minor = VersionReq::parse("^0.2.3").unwrap();
    assert!(caret_zero_minor.matches(&Version::parse("0.2.9").unwrap()));
    assert!(!caret_zero_minor.matches(&Version::parse("0.3.0").unwrap()));
    assert!(!caret_zero_minor.matches(&Version::parse("0.2.2").unwrap()));

    let caret_zero_patch = VersionReq::parse("^0.0.3").unwrap();
    assert!(caret_zero_patch.matches(&Version::parse("0.0.3").unwrap()));
    assert!(!caret_zero_patch.matches(&Version::parse("0.0.4").unwrap()));

    let tilde = VersionReq::parse("~1.2").unwrap();
    assert!(tilde.matches(&Version::parse("1.2.9").unwrap()));
    assert!(!tilde.matches(&Version::parse("1.3.0").unwrap()));

    let exact = VersionReq::parse("=1.2.3").unwrap();
    assert!(exact.matches(&Version::parse("1.2.3").unwrap()));
    assert!(!exact.matches(&Version::parse("1.2.4").unwrap()));

    let star = VersionReq::parse("*").unwrap();
    assert!(star.matches(&Version::parse("9.9.9").unwrap()));
    assert!(!star.matches(&Version::parse("1.0.0-rc.1").unwrap()));
}

#[test]
fn sparse_index_handles_case_insensitive_lookup_and_invalid_lines() {
    let mut index = SparseIndex::new();
    let err = index
        .insert_text("o/bad", "{\"name\":\"o/bad\"}\n")
        .expect_err("missing vers/cksum");
    assert_eq!(err.line, 1);

    index
        .insert_text(
            "O/Geo",
            "{\"name\":\"o/geo\",\"vers\":\"1.0.0\",\"cksum\":\"sha256:aa\",\"deps\":[{\"package\":\"o/vec\",\"req\":\"^1\",\"import\":\"Vec\"}]}\n",
        )
        .expect("valid sparse text");
    let summaries = index.summaries("o/geo").expect("present");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].dependencies[0].label, "Vec");
    assert!(index.record("O/GEO", &Version::new(1, 0, 0)).is_some());
}

struct UnavailableIndex;

impl Index for UnavailableIndex {
    fn summaries(
        &self,
        package: &str,
    ) -> Result<Vec<aevia_resolve::Summary>, IndexError> {
        Err(IndexError::unavailable(package, "offline"))
    }
}

#[test]
fn resolver_propagates_unavailable_index_and_handles_locked_yanked_versions() {
    let roots = [Root {
        id: "app".to_string(),
        dependencies: vec![Dependency::new("o/a", VersionReq::parse("^1").unwrap())],
    }];
    let err = resolve(&roots, &UnavailableIndex, &Options::default()).expect_err("offline");
    assert!(matches!(err, ResolveError::Index(e) if e.kind == IndexErrorKind::Unavailable));

    let mut index = MemoryIndex::new();
    index.add_yanked("o/a", "1.2.0", &[]);
    index.add("o/a", "1.0.0", &[]);

    // Unlocked avoids yanked 1.2.0 and picks 1.0.0.
    let unlocked = resolve(&roots, &index, &Options::default()).expect("picks 1.0.0");
    assert_eq!(unlocked.packages[0].version, Version::new(1, 0, 0));

    // Locked 1.2.0 is allowed to select the yanked version.
    let mut opts = Options::default();
    opts.locked
        .entry("o/a".to_string())
        .or_default()
        .insert(Version::new(1, 2, 0));
    let locked = resolve(&roots, &index, &opts).expect("picks locked 1.2.0");
    assert_eq!(locked.packages[0].version, Version::new(1, 2, 0));
}
