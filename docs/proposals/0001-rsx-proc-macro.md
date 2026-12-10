# Proposal 0001 — RSX-style proc-macro: JSX-like syntax lowering into AppTree

## Status

`Proposed` — Sprint 7+ candidate, not currently scheduled. Written
2026-12-10, migrated from issue [#76](https://github.com/mikbry/ui/issues/76).

## Motivation

The `mikui-rsx` placeholder crate was deleted from the workspace in #74
(Sprint 6 hygiene catch-up) to clear unused workspace surface. The deletion
was operator-ratified with the explicit understanding that **RSX-style
syntax remains a real Sprint 7+ direction** for mikui, not an abandoned one.
This proposal preserves that design intent so it doesn't get lost in the
audit roadmap.

mikui's identity (per the README) is "React/shadcn in Rust." The fluent
builder API is the *implementation*; React itself uses JSX. An RSX-style
proc-macro that lowers JSX-like syntax into the builder is the natural
ergonomic ceiling for the consumer-facing API.

## Design sketch

```rust
// Current builder API (mikui's identity today):
Mikui::new()?
    .child(View::new().class("flex-col gap-4")
        .child(Text::new("Hello").variant(TextVariant::Heading1))
        .child(Button::new("Save").on_press(|| save())))
    .run()

// Future RSX equivalent:
mikui::run! {
    <Mikui>
        <View class="flex-col gap-4">
            <Text variant={TextVariant::Heading1}>"Hello"</Text>
            <Button on_press={|| save()}>"Save"</Button>
        </View>
    </Mikui>
}
```

Both paths produce the same `mikui_runtime::AppTree`. The RSX layer is
sugar; the runtime is the substrate.

## Scope and prerequisites

When this proposal is picked up, it requires:

1. **Re-add the `mikui-rsx` crate** to the workspace (the deletion in #74
   made this clean to re-add).
2. **Codex pre-implementation review** (substrate-tier work introduces new
   architectural surface — Sprint 4 retro Lesson 1 hard rule). The
   round-N prompt needs to cover:
   - RSX syntax tier — which JSX-like features does the macro support?
     (attributes, children, expressions, slot/conditional, loops,
     fragments)
   - Macro hygiene + error messages — what does a parse error on a
     malformed `<View>` look like? Sourcemap to the call site?
   - Class-string interpolation — `class="flex {is_active ? "bg-blue" :
     ""}"` shape?
   - Event handler closures — same `on_press={|| ...}` shape as the
     builder API?
   - State + context propagation — does the macro need to know about
     `State<T>` / context providers?
3. **Decide RSX vs builder coexistence** — both paths produce the same
   `AppTree`, but the macro and the builder need to interop cleanly
   (mixed code: some components built via RSX, some via builder, in the
   same tree).
4. **Implementation**: `syn` + `quote` + `proc-macro2` for the macro
   itself; integration tests; doctests covering the macro.
5. **An ADR** under `docs/architecture/` documenting the RSX design
   decisions actually made, once implemented — this proposal gets
   promoted to that ADR (see [the proposals index](README.md#when-a-proposal-becomes-an-adr)).
6. **CHANGELOG entry** + README update positioning RSX alongside the
   builder.

## Out of scope

- The actual implementation (Sprint 7+ feature work).
- Replacing the builder API with RSX (the builder is mikui's identity per
  the README; RSX is sugar on top, not a replacement).
- Migrating existing examples to RSX (separate decision per example).
- A non-macro JSX-like syntax (e.g. a `view!` builder-DSL macro — that's a
  different design choice).

## Dependencies

- **Depends on**: Sprint 4 substrate (#51, merged), Sprint 5 bridge (#56,
  merged). Both shipped.
- **Blocks**: nothing in the current roadmap; RSX is purely a
  consumer-ergonomics improvement on top of the existing `AppTree`
  substrate.
- **Related**: #74 (the deletion that paved the way for this clean
  re-add), the operator's "React/shadcn in Rust" identity discipline.

## Sprint targeting

Currently unscheduled. Candidate Sprint 7+ alongside the other
text/vector2d/a11y issues (#61-#68). Sprint planning will pick the order
based on operator priority — RSX may slot before or after Slug text
rendering depending on what shadcn parity (#61-#68's adjacent work) needs
first.
