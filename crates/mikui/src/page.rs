//! The query of the page's address, such as `?lang=he`.

/// The query of the page's address with its `?`, or an empty string.
///
/// Where there is no page (any target but the Web renderer on wasm32), it is
/// what [`replace_page_query`] last set on this thread.
pub fn page_query() -> String {
    #[cfg(all(target_arch = "wasm32", feature = "web"))]
    return web_sys::window()
        .and_then(|window| window.location().search().ok())
        .unwrap_or_default();
    #[cfg(not(all(target_arch = "wasm32", feature = "web")))]
    QUERY.with_borrow(String::clone)
}

/// Loads the page again with this query in place of its own. The fragment stays
/// and no history entry is added.
///
/// Where there is no page, it only keeps the query for [`page_query`].
pub fn replace_page_query(query: &str) {
    let query = format!("?{}", query.trim_start_matches('?'));
    #[cfg(all(target_arch = "wasm32", feature = "web"))]
    if let Some(window) = web_sys::window() {
        let location = window.location();
        let hash = location.hash().unwrap_or_default();
        let _ = location.replace(&format!("{query}{hash}"));
    }
    #[cfg(not(all(target_arch = "wasm32", feature = "web")))]
    QUERY.set(if query == "?" { String::new() } else { query });
}

#[cfg(not(all(target_arch = "wasm32", feature = "web")))]
thread_local! {
    static QUERY: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_page_the_query_is_kept() {
        assert_eq!(page_query(), "");
        replace_page_query("lang=he");
        assert_eq!(page_query(), "?lang=he");
        replace_page_query("?");
        assert_eq!(page_query(), "");
    }
}
