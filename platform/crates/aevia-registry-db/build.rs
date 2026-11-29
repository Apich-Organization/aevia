//! Build script to re-run compilation when SQLx migrations change.

fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
