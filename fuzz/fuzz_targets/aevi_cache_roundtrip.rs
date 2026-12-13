#![no_main]

use aevia_core::compile;
use aevia_core::disk_cache::DiskCache;
use aevia_core::disk_cache::KeyInputs;
use aevia_core::disk_cache::decode_untrusted_bytes;
use aevia_core::disk_cache::encode_entry_bytes;
use aevia_core::disk_cache::interface_digest;
use aevia_core::disk_cache::rehash_aevi_envelope;
use aevia_types::check::CheckOptions;
use aevia_types::persist;
use arbitrary::Arbitrary;
use arbitrary::Unstructured;
use libfuzzer_sys::fuzz_target;

#[derive(Arbitrary, Debug)]
struct FuzzModuleSpec {
    include_adt: bool,
    include_generic_adt: bool,
    include_theorem: bool,
    include_predicate: bool,
    include_contract: bool,
    const_val: i16,
    mut_offset: u16,
    mut_xor: u8,
    truncate_tail: u8,
}

impl FuzzModuleSpec {
    fn to_source(&self) -> String {
        let mut src = String::from("module FuzzMod\n");
        if self.include_adt {
            src.push_str(
                "type Tree = | Leaf(Int) | Node(Tree, Tree)\n\
                 fn sum_tree(t: Tree): Int = match t with | Leaf(v) -> v | Node(l, r) -> sum_tree(l) + sum_tree(r)\n",
            );
        }
        if self.include_generic_adt {
            src.push_str("type Pair = | Pair(Int, Int)\n");
        }
        if self.include_predicate {
            src.push_str("@predicate\nfn pos_pred(x: Real): Prop = x > 0\n");
        }
        if self.include_theorem {
            src.push_str(
                "@theorem\n@budget(nodes = 512, time_ms = 50)\n\
                 fn nonneg_sq(x: Real): Prop = x^2 >= 0\n",
            );
        }
        if self.include_contract {
            src.push_str("@contract(requires = x > 0)\nfn inv(x: Real): Real = 1 / x\n");
        }
        src.push_str(&format!(
            "fn fuzz_entry(x: Int): Int = x + {}\n",
            self.const_val
        ));
        src
    }
}

fuzz_target!(|data: &[u8]| {
    // 1. Raw untrusted bytes directly into the .aevi decoder.
    let _ = decode_untrusted_bytes(data, [0u8; 16], 0);

    // 2. Structured Aevia module -> compile -> in-memory .aevi roundtrip + deep body mutation.
    let mut u = Unstructured::new(data);
    let Ok(spec) = FuzzModuleSpec::arbitrary(&mut u) else {
        return;
    };
    let source = spec.to_source();
    let compiled = compile("fuzz_roundtrip.aev", &source);
    if compiled.diagnostics.has_errors() {
        return;
    }
    let Some(iface_digest) = interface_digest(&compiled.checked.interface()) else {
        return;
    };
    let cache = DiskCache::at(std::path::PathBuf::from("unused-in-memory"));
    let Some(key) = cache.key(&KeyInputs {
        text: &source,
        file: 0,
        path: &["FuzzMod".to_owned()],
        identity: &None,
        bindings: &[],
        reexports: &[],
        options: &CheckOptions::default(),
        interfaces: &[],
    }) else {
        return;
    };
    let Some(encoded) = encode_entry_bytes(
        &key,
        0,
        iface_digest,
        &compiled.diagnostics,
        &compiled.checked,
    ) else {
        return;
    };

    // Valid roundtrip + deterministic re-encode check.
    let decoded = decode_untrusted_bytes(&encoded, key.digest(), 0)
        .expect("valid .aevi envelope must decode");
    assert_eq!(decoded.interface, iface_digest);
    let reencoded = encode_entry_bytes(
        &key,
        0,
        decoded.interface,
        &decoded.diagnostics,
        &decoded.module,
    )
    .expect("re-encode must succeed");
    assert_eq!(
        encoded, reencoded,
        "roundtrip re-encode must be deterministic"
    );

    // Wrong FileId and wrong Digest must be rejected.
    assert!(decode_untrusted_bytes(&encoded, key.digest(), 1).is_none());
    let mut bad_digest = key.digest();
    bad_digest[0] ^= 0xff;
    assert!(decode_untrusted_bytes(&encoded, bad_digest, 0).is_none());

    // Fresh ADT ID remapping roundtrip.
    if let Ok(fresh) = persist::decode_fresh::<aevia_types::check::CheckedModule>(
        &persist::encode(&compiled.checked).expect("persist::encode"),
    ) {
        assert_eq!(
            persist::encode(&fresh).expect("re-encode fresh"),
            persist::encode(&compiled.checked).expect("encode orig")
        );
    }

    // 3. Checksum-valid body mutations reaching deep into persist::decode / bincode_next.
    if encoded.len() > 44 {
        let mut body_mut = encoded.clone();
        let body_len = body_mut.len() - 40;
        let idx = 40 + (usize::from(spec.mut_offset) % body_len);
        body_mut[idx] ^= spec.mut_xor.max(1);
        let rehashed = rehash_aevi_envelope(body_mut);
        let _ = decode_untrusted_bytes(&rehashed, key.digest(), 0);

        let mut trunc = encoded;
        let cut = trunc
            .len()
            .saturating_sub(usize::from(spec.truncate_tail % 16).max(1));
        trunc.truncate(cut.max(40));
        let rehashed_trunc = rehash_aevi_envelope(trunc);
        let _ = decode_untrusted_bytes(&rehashed_trunc, key.digest(), 0);
    }
});
