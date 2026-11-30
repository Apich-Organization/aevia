//! Regression: malformed input must terminate (the parser used to loop forever
//! allocating when a declaration keyword appeared inside an unclosed
//! delimiter in a `do` block).

use aevia_syntax::lex;
use aevia_syntax::parse_module;
use std::sync::mpsc;
use std::time::Duration;

fn terminates(source: &str) -> bool {
    let (tx, rx) = mpsc::channel();
    let owned = source.to_string();
    std::thread::spawn(move || {
        if let Ok(lexed) = lex(0, &owned) {
            let _ = parse_module(0, &owned, &lexed);
        }
        let _ = tx.send(());
    });
    rx.recv_timeout(Duration::from_secs(20)).is_ok()
}

#[test]
fn unclosed_call_in_do_block_followed_by_test_terminates() {
    assert!(terminates(
        "fn main(): IO Unit = do\n    f(1)(\n\ntest \"t\" = 1\n"
    ));
}

#[test]
fn unclosed_delimiters_before_each_declaration_keyword_terminate() {
    for keyword in [
        "let b = 1",
        "fn g(x) = x",
        "type T = A",
        "import Foo",
        "test \"t\" = 1",
    ] {
        for opener in ["(", "[", "{"] {
            let source = format!("fn main(): IO Unit = do\n    f(1){opener}\n\n{keyword}\n");
            assert!(terminates(&source), "hang on {source:?}");
        }
    }
}

#[test]
fn unclosed_delimiters_in_layout_blocks_terminate() {
    assert!(terminates("let a =\n    let b = f(\n\ntest \"t\" = 1\n"));
    assert!(terminates("let a =\n    fn g(x) = (\n\ntest \"t\" = 1\n"));
}
