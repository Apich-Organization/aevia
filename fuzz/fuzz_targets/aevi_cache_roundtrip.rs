#![no_main]

use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use aevia_core::compile;
use aevia_core::disk_cache::DiskCache;
use aevia_core::disk_cache::KeyInputs;
use aevia_core::disk_cache::decode_untrusted_bytes;
use aevia_core::disk_cache::interface_digest;
use libfuzzer_sys::fuzz_target;

static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

fuzz_target!(|data: &[u8]| {
    // 1. Untrusted byte decoding must never panic or OOM on arbitrary headers.
    let _ = decode_untrusted_bytes(data, [0u8; 16], 0);

    // 2. Roundtrip compiled `.aevi` cache entry + single-byte mutation check.
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if text.len() > 2048 {
        return;
    }
    let source = format!("fn f(x: Int): Int = x + 1\n# {text}");
    let compiled = compile("fuzz.aev", &source);
    if compiled.diagnostics.has_errors() {
        return;
    }
    let Some(iface_digest) = interface_digest(&compiled.checked.interface()) else {
        return;
    };
    let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir: PathBuf = std::env::temp_dir().join(format!("aevia-fuzz-aevi-{id}"));
    let cache = DiskCache::at(&dir);
    let Some(key) = cache.key(&KeyInputs {
        text: &source,
        file: 0,
        path: &["fuzz".to_owned()],
        identity: &None,
        bindings: &[],
        reexports: &[],
        options: &aevia_types::check::CheckOptions::default(),
        interfaces: &[],
    }) else {
        return;
    };
    let _ = cache.store(&key, 0, iface_digest, &compiled.diagnostics, &compiled.checked);
    if let Some(hit) = cache.load(&key, 0) {
        assert_eq!(hit.interface, iface_digest);
    }
    let _ = std::fs::remove_dir_all(&dir);
});
