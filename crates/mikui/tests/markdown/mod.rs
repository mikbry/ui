//! Reading the code blocks of a document, for the tests that compare them.

pub fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The contents of the `rust` code blocks of `markdown`, with LF line ends.
pub fn rust_blocks(markdown: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    // The open fence: its contents so far, and whether it is Rust.
    let mut open: Option<(String, bool)> = None;
    for line in lf(markdown).lines() {
        match (&mut open, line.strip_prefix("```")) {
            (None, Some(info)) => {
                let language = info.split([',', ' ']).next();
                open = Some((String::new(), language == Some("rust")));
            }
            (Some(_), Some("")) => {
                if let Some((body, true)) = open.take() {
                    blocks.push(body);
                }
            }
            (Some((body, _)), _) => {
                body.push_str(line);
                body.push('\n');
            }
            (None, None) => {}
        }
    }
    assert!(open.is_none(), "unclosed code block");
    blocks
}
