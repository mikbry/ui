//! Panics in the browser. There a panic does not unwind: it stops the code with
//! a trap, which only the page can catch. So the code is called through the page.
//!
//! No destructor of the stopped code runs. What it held stays allocated, and a
//! borrow it held stays taken unless [`catch`] was called inside that borrow.

#[cfg(target_arch = "wasm32")]
mod page {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = Reflect, js_name = apply, catch)]
        fn apply(
            run: &mut dyn FnMut(),
            this: &JsValue,
            arguments: Vec<JsValue>,
        ) -> Result<JsValue, JsValue>;

        #[wasm_bindgen(js_name = String, catch)]
        fn string(error: &JsValue) -> Result<String, JsValue>;

        #[wasm_bindgen(js_namespace = console, js_name = error)]
        fn log(error: &JsValue);
    }

    /// Run `run`, and return the page's error if it is stopped.
    pub(in crate::state) fn catch<R>(run: impl FnOnce() -> R) -> Result<R, JsValue> {
        let mut result = None;
        // Taken out before it runs, so stopped code is never dropped again.
        let mut run = Some(run);
        let called = apply(
            &mut || result = run.take().map(|run| run()),
            &JsValue::UNDEFINED,
            Vec::new(),
        );
        match (called, result) {
            (Ok(_), Some(result)) => Ok(result),
            (Ok(_), None) => unreachable!("the page calls the function"),
            (Err(error), unset) => {
                std::mem::forget(unset);
                Err(error)
            }
        }
    }

    /// The result of [`catch`], or go on with its error.
    pub(in crate::state) fn resume<R>(result: Result<R, JsValue>) -> R {
        result.unwrap_or_else(|error| wasm_bindgen::throw_val(error))
    }

    /// Show a caught error in the console, as an uncaught one would be, and
    /// return its text.
    pub(in crate::state) fn report(error: &JsValue) -> String {
        log(error);
        string(error).unwrap_or_default()
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) use page::{catch, report, resume};

/// Elsewhere a panic unwinds through this and releases what it passes.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn catch<R>(run: impl FnOnce() -> R) -> Result<R, std::convert::Infallible> {
    Ok(run())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn resume<R>(result: Result<R, std::convert::Infallible>) -> R {
    match result {
        Ok(result) => result,
        Err(error) => match error {},
    }
}
