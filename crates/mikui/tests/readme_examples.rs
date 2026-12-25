//! The README's `rust` blocks are the examples of this crate, compared as whole
//! files (#1239). The examples themselves are compiled by `cargo test`.

mod markdown;

use markdown::{lf, rust_blocks};

const README: &str = include_str!("../../../README.md");
const HELLO_ROOT: &str = include_str!("../examples/hello_root.rs");

/// The examples the README shows, in its order.
const SHOWN: [(&str, &str); 2] = [
    (
        "examples/run_view.rs",
        include_str!("../examples/run_view.rs"),
    ),
    ("examples/hello.rs", include_str!("../examples/hello.rs")),
];

/// What differs between the `rust` blocks of `markdown` and `examples`.
fn compare(markdown: &str, examples: &[(&str, &str)]) -> Result<(), String> {
    let blocks = rust_blocks(markdown);
    if blocks.len() != examples.len() {
        let names: Vec<_> = examples.iter().map(|(name, _)| *name).collect();
        return Err(format!(
            "README.md has {} rust blocks for the examples {names:?}: each block needs one",
            blocks.len()
        ));
    }
    for (block, (name, example)) in blocks.iter().zip(examples) {
        if *block != lf(example) {
            return Err(format!(
                "README.md and crates/mikui/{name} differ: update {name}"
            ));
        }
    }
    Ok(())
}

#[test]
fn the_readme_rust_blocks_are_the_examples() {
    if let Err(message) = compare(README, &SHOWN) {
        panic!("{message}");
    }
}

#[test]
fn hello_root_is_hello_with_the_root_import() {
    let hello = lf(SHOWN[1].1);
    let import = "use mikui::prelude::*;\n";
    assert_eq!(hello.matches(import).count(), 1, "examples/hello.rs");
    assert_eq!(
        lf(HELLO_ROOT),
        hello.replace(import, "use mikui::*;\n"),
        "update examples/hello_root.rs"
    );
}

#[test]
fn a_changed_line_and_a_missing_block_are_found() {
    let examples = [("a.rs", "fn a() {}\n"), ("b.rs", "fn b() {}\n")];
    let text = "```rust\nfn a() {}\n```\n```sh\nls\n```\n```rust\nfn b() {}\n```\n";
    assert_eq!(compare(text, &examples), Ok(()));
    assert_eq!(compare(&text.replace('\n', "\r\n"), &examples), Ok(()));

    let changed = compare(&text.replace("fn b()", "fn c()"), &examples);
    assert!(changed.unwrap_err().contains("update b.rs"));
    let missing = compare("```rust\nfn a() {}\n```\n", &examples);
    assert!(missing.unwrap_err().contains("has 1 rust blocks"));
}
