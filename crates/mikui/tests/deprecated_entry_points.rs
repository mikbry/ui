//! `Mikui`, `app()` and `run!` still compile and each warns (#1238). An
//! `expect` that meets no warning fails, so each test holds one old name.

#![deny(warnings)]

#[test]
fn mikui_is_deprecated_and_still_compiles() {
    #[expect(deprecated)]
    fn old() -> Result<(), mikui::MikuiError> {
        mikui::Mikui::new()?.child(mikui::Text::new("hello")).run()
    }
    let _ = old as fn() -> Result<(), mikui::MikuiError>;
}

#[test]
fn app_is_deprecated_and_still_compiles() {
    #[expect(deprecated)]
    let old = mikui::app;
    let _ = old;
}

struct Stub;

impl Stub {
    fn run(self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn the_run_macro_is_deprecated_and_still_compiles() {
    #[expect(deprecated)]
    fn old() -> std::io::Result<()> {
        mikui::run!(|| Ok::<_, String>(Stub), console)
    }
    old().expect("the stub runs");
}
