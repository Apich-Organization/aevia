//! Lexical identities for user symbols and generated calculus coordinates.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

/// A literal `#` in source is encoded as `##`. An unpaired `#` introduces
/// an identity suffix. Keeping these namespaces separate lets existing
/// identifiers retain their public spelling, including in `repr`.
pub(crate) fn allocate(
    counts: &mut HashMap<String, u32>,
    display: &str,
    function: bool,
) -> Option<String> {
    let key = if function {
        format!("function:{display}")
    } else {
        format!("scalar:{display}")
    };
    let count = counts.entry(key).or_default();
    *count = count.checked_add(1)?;
    let spelling = display.replace('#', "##");
    Some(if function {
        format!("{spelling}#fn{count}")
    } else if *count > 1 || matches!(display, "pi" | "e" | "E" | "oo") {
        format!("{spelling}#{count}")
    } else {
        spelling
    })
}

pub(crate) fn coordinate() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("x#diff{id}")
}

pub(crate) fn function2(display: &str) -> Option<String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
        .ok()?;
    let spelling = display.replace('#', "##");
    Some(format!("{spelling}#fn2_{id}"))
}

/// Render a local or round-tripped symbol. Foreign expressions can ask to
/// keep numbered scalar identities, as their representation always has.
pub(crate) fn display(
    name: &str,
    keep_scalar_suffix: bool,
) -> Cow<'_, str> {
    let base = name
        .rsplit_once('#')
        .and_then(|(base, suffix)| {
            let literal = base.bytes().rev().take_while(|&byte| byte == b'#').count() % 2 == 1;
            if literal {
                return None;
            }
            let digits =
                |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
            let generated = suffix
                .strip_prefix("diff")
                .or_else(|| suffix.strip_prefix("fn2_"))
                .or_else(|| suffix.strip_prefix("fn"));
            ((!keep_scalar_suffix && digits(suffix)) || generated.is_some_and(digits))
                .then_some(base)
        })
        .unwrap_or(name);
    if base.contains("##") {
        Cow::Owned(base.replace("##", "#"))
    } else {
        Cow::Borrowed(base)
    }
}
