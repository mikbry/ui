#pragma once

// Use the cbindgen-generated C header directly — the prior hand-maintained
// forward declarations drifted from the FFI when the Sprint 4 handle API
// landed. Include the generated header instead.
#include "../../crates/c/include/mikui.h"

#include <exception>
#include <functional>
#include <memory>
#include <stdexcept>
#include <string>
#include <utility>
#include <vector>

namespace mikui {

/// Exception thrown when mikui operations fail.
class MikuiException : public std::runtime_error {
public:
    explicit MikuiException(const std::string& message)
        : std::runtime_error(message) {}

    explicit MikuiException(MikuiErrorCode code, const std::string& message)
        : std::runtime_error(message), error_code_(code) {}

    MikuiErrorCode code() const noexcept { return error_code_; }

private:
    MikuiErrorCode error_code_ = MIKUI_RUNTIME_ERROR;
};

/// Button variant enumeration — wire-compatible with `MIKUI_BUTTON_*`.
enum class ButtonVariant : int {
    Primary = 0,
    Secondary = 1,
    Destructive = 2,
    Outline = 3,
    Ghost = 4,
    Link = 5,
};

/// Text variant enumeration — wire-compatible with `MIKUI_TEXT_*`.
enum class TextVariant : int {
    Body = 0,
    Heading1 = 1,
    Heading2 = 2,
    Heading3 = 3,
    Caption = 4,
    Label = 5,
    Code = 6,
};

/// Image fit enumeration — wire-compatible with `MIKUI_IMAGE_FIT_*` (#320).
enum class ImageFit : int {
    Contain = 0,
    Cover = 1,
};

/// Sentinel value for "no callback" on a button.
inline constexpr MikuiActionId kNoAction{UINT32_MAX, UINT32_MAX};

/// Sentinel returned when a child-constructor call fails (invalid class,
/// stale parent, etc.).
inline constexpr MikuiNodeId kInvalidNode{UINT32_MAX, UINT32_MAX};

/// Strongly-typed wrapper around `MikuiNodeId`. Construction is implicit so
/// fluent chaining feels natural; equality compares both index and
/// generation (the use-after-free guard).
class NodeId {
public:
    NodeId() = default;
    NodeId(MikuiNodeId raw) : raw_(raw) {}

    bool valid() const noexcept {
        return raw_.index != kInvalidNode.index || raw_.generation != kInvalidNode.generation;
    }
    MikuiNodeId raw() const noexcept { return raw_; }
    uint32_t index() const noexcept { return raw_.index; }
    uint32_t generation() const noexcept { return raw_.generation; }

    bool operator==(const NodeId& other) const noexcept {
        return raw_.index == other.raw_.index && raw_.generation == other.raw_.generation;
    }
    bool operator!=(const NodeId& other) const noexcept { return !(*this == other); }

private:
    MikuiNodeId raw_ = kInvalidNode;
};

/// Strongly-typed wrapper around `MikuiSelector` (#592) — mirrors
/// `mikui_runtime::interact::Selector` via named factories instead of raw
/// field assignment. `raw()` is only valid for the lifetime of `*this`
/// (it borrows `text_`'s storage the same way the Rust `Selector<'a>` it
/// mirrors borrows a `&'a str`); a temporary `Selector` passed directly
/// into an `App` method lives long enough, per C++'s own
/// full-expression lifetime rule.
class Selector {
public:
    /// A `Button`'s visible label, or a `Text` node's content, matched
    /// exactly.
    static Selector label(const std::string& text) {
        return Selector(MIKUI_SELECTOR_LABEL, text);
    }
    /// A `TextField`'s placeholder, matched exactly.
    static Selector placeholder(const std::string& text) {
        return Selector(MIKUI_SELECTOR_PLACEHOLDER, text);
    }
    /// One whitespace-separated token in the node's raw class string,
    /// matched exactly. Named `byClass` (not `class`, a C++ keyword).
    static Selector byClass(const std::string& token) {
        return Selector(MIKUI_SELECTOR_CLASS, token);
    }
    /// The `NodeId` handle itself — see
    /// `mikui_runtime::interact::Selector::Id`'s own doc for why a caller
    /// that already has one still goes through this path.
    static Selector id(NodeId node) { return Selector(node); }

    MikuiSelector raw() const {
        MikuiSelector sel{};
        sel.kind = kind_;
        // Unlike `viewChild`'s `className`, `text` is never NULL here even
        // when empty: `read_str` (unlike `read_class`) rejects a NULL
        // pointer outright, and `label("")`/`placeholder("")` are
        // legitimate selectors (an empty label/placeholder is still a
        // value a node can match) — `kind_ == MIKUI_SELECTOR_ID`'s own
        // `text_` is simply unused on the C side, so passing it
        // unconditionally is safe either way.
        sel.text = text_.c_str();
        sel.id = id_.raw();
        return sel;
    }

private:
    Selector(int kind, std::string text) : kind_(kind), text_(std::move(text)) {}
    explicit Selector(NodeId node) : kind_(MIKUI_SELECTOR_ID), id_(node) {}

    int kind_;
    std::string text_;
    NodeId id_;
};

/// RAII wrapper for mikui applications using the Sprint 4 handle-based API.
class App {
public:
    /// Create a new mikui application.
    App() : app_(mikui_app_new()) {
        if (!app_) {
            throw MikuiException(MIKUI_INITIALIZATION_FAILED,
                                "Failed to initialize mikui application");
        }
    }

    ~App() {
        if (app_) {
            mikui_app_free(app_);
        }
    }

    // No copy.
    App(const App&) = delete;
    App& operator=(const App&) = delete;

    // Move-only.
    App(App&& other) noexcept
        : app_(other.app_),
          callbacks_(std::move(other.callbacks_)),
          pending_exception_(std::move(other.pending_exception_)) {
        other.app_ = nullptr;
        other.pending_exception_ = nullptr;
        rebindCallbackOwners();
    }
    App& operator=(App&& other) noexcept {
        if (this != &other) {
            if (app_) {
                mikui_app_free(app_);
            }
            app_ = other.app_;
            callbacks_ = std::move(other.callbacks_);
            pending_exception_ = std::move(other.pending_exception_);
            other.app_ = nullptr;
            other.pending_exception_ = nullptr;
            rebindCallbackOwners();
        }
        return *this;
    }

    /// Root node — children attach under this or one of its descendants.
    NodeId root() const { return NodeId(mikui_app_root(app_)); }

    /// Append a `View` under `parent`.
    NodeId viewChild(NodeId parent, const std::string& className = "") {
        return NodeId(mikui_app_view_child(app_, parent.raw(),
                                          className.empty() ? nullptr : className.c_str()));
    }

    /// Append a `ScrollArea` under `parent` (#339) — a viewport-clipping
    /// container. Mirrors `viewChild` exactly; the only difference is the
    /// `NodeKind` tag a layout engine/renderer dispatches on (#562).
    NodeId scrollAreaChild(NodeId parent, const std::string& className = "") {
        return NodeId(mikui_app_scroll_area_child(app_, parent.raw(),
                                                 className.empty() ? nullptr : className.c_str()));
    }

    /// Append a `Text` under `parent`.
    NodeId textChild(NodeId parent, const std::string& content,
                     TextVariant variant = TextVariant::Body,
                     const std::string& className = "") {
        return NodeId(mikui_app_text_child(
            app_, parent.raw(), content.c_str(), static_cast<int>(variant),
            className.empty() ? nullptr : className.c_str()));
    }

    /// Append a `Button` under `parent`. A disabled button (#245) dims on
    /// every backend and suppresses UI activation; explicit action firing is unchanged.
    NodeId buttonChild(NodeId parent, const std::string& label,
                       ButtonVariant variant = ButtonVariant::Primary,
                       const std::string& className = "",
                       MikuiActionId onPress = kNoAction,
                       bool disabled = false) {
        return NodeId(mikui_app_button_child_with_disabled(
            app_, parent.raw(), label.c_str(), static_cast<int>(variant),
            className.empty() ? nullptr : className.c_str(), onPress,
            disabled ? 1 : 0));
    }

    /// Append a `TextField` under `parent` (#592 follow-up to #312's
    /// runtime shape): the node kind `setValue`/`setFocus` operate on.
    /// `id` is the HTML `id` attribute `mikui-web` sets on the rendered
    /// `<input>` when present; empty renders none.
    NodeId textFieldChild(NodeId parent, const std::string& value = "",
                          const std::string& placeholder = "",
                          const std::string& className = "",
                          bool disabled = false, bool invalid = false,
                          const std::string& id = "") {
        return NodeId(mikui_app_text_field_child(
            app_, parent.raw(), value.c_str(), placeholder.c_str(),
            className.empty() ? nullptr : className.c_str(),
            disabled ? 1 : 0, invalid ? 1 : 0,
            id.empty() ? nullptr : id.c_str()));
    }

    /// Append an `Image` under `parent`, sourced from already-encoded PNG
    /// or WebP `bytes` (#320, mirroring `mikui_core::components::Image::
    /// from_encoded` at the FFI layer). Sniffs the format and decodes once
    /// to recover width/height; `bytes` itself becomes the node's source.
    /// Returns an invalid `NodeId` (see `NodeId::valid()`) if `bytes`
    /// does not decode as a recognized format.
    NodeId imageChildFromBytes(NodeId parent, const std::vector<uint8_t>& bytes,
                               ImageFit fit = ImageFit::Contain,
                               const std::string& className = "") {
        return NodeId(mikui_app_image_child_from_bytes(
            app_, parent.raw(), bytes.data(), bytes.size(),
            static_cast<int>(fit),
            className.empty() ? nullptr : className.c_str()));
    }

    /// Append an `Image` under `parent`, sourced from a GPU texture the
    /// host already registered with its own renderer (#320, mirroring
    /// `mikui_core::components::Image::from_texture` at the FFI layer —
    /// this crate never touches a real GPU resource to ask a texture its
    /// size). `width`/`height` are the host's own.
    NodeId imageChildFromTexture(NodeId parent, uint64_t textureHandle,
                                 uint32_t width, uint32_t height,
                                 ImageFit fit = ImageFit::Contain,
                                 const std::string& className = "") {
        return NodeId(mikui_app_image_child_from_texture(
            app_, parent.raw(), textureHandle, width, height,
            static_cast<int>(fit),
            className.empty() ? nullptr : className.c_str()));
    }

    /// Remove `node` and every descendant from the tree, unregistering any
    /// action a removed `Button` held (#83). Throws via `checkResult` if
    /// `node` is stale/missing or names the root (#562).
    void removeNode(NodeId node) {
        MikuiResult result = mikui_app_remove_node(app_, node.raw());
        checkResult(result);
    }

    /// Register a C++ callable as an action callback. The returned id
    /// is what `buttonChild`/`fireAction` accept. The callable is
    /// heap-allocated and owned by `App` for its own lifetime; its address
    /// is passed straight through as the C binding's `user_data` — the
    /// same ownership contract `mikui_app_register_callback` documents,
    /// with no separate lookup table or thread-local "current app" to
    /// keep in sync (the prior scheme set no such state, so a registered
    /// callback could never actually fire).
    MikuiActionId registerCallback(std::function<void()> fn) {
        auto owned = std::make_unique<CallbackEntry>(CallbackEntry{this, std::move(fn)});
        MikuiActionId id = mikui_app_register_callback(app_, &trampoline, owned.get());
        callbacks_.push_back(std::move(owned));
        return id;
    }

    /// Fire a registered callback directly, without driving the
    /// interactive console — mirrors `mikui_app_fire_action`, which the C
    /// header documents as existing for test harnesses.
    void fireAction(MikuiActionId id) {
        MikuiResult result = mikui_app_fire_action(app_, id);
        rethrowPendingCallbackException();
        checkResult(result);
    }

    /// Resolve `selector` to exactly one live node (#592). Returns an
    /// invalid `NodeId` (see `NodeId::valid()`) if it matched zero or
    /// more than one — mirrors every `*Child` constructor's
    /// sentinel-on-failure convention rather than throwing, since "not
    /// found" is an ordinary, expected outcome for a selector lookup.
    NodeId resolve(const Selector& selector) {
        return NodeId(mikui_app_resolve(app_, selector.raw()));
    }

    /// Resolve `selector` to an enabled `Button` with a registered
    /// `on_press` and fire it — the C++-equivalent of a real click,
    /// through a selector instead of the `MikuiActionId` `fireAction`
    /// already takes.
    void press(const Selector& selector) {
        MikuiResult result = mikui_app_press(app_, selector.raw());
        rethrowPendingCallbackException();
        checkResult(result);
    }

    /// Resolve `selector` to an enabled `TextField` and replace its
    /// value — the C++-equivalent of typing into it.
    void setValue(const Selector& selector, const std::string& value) {
        MikuiResult result = mikui_app_set_value(app_, selector.raw(), value.c_str());
        checkResult(result);
    }

    /// Resolve `selector` to an enabled `TextField` and focus it — the
    /// C++-equivalent of a click/Tab landing on it.
    void setFocus(const Selector& selector) {
        MikuiResult result = mikui_app_set_focus(app_, selector.raw());
        checkResult(result);
    }

    /// Run the real interactive console backend (Sprint 4 restored
    /// the actual backend invocation; the round-7 stub `println` is gone).
    void runConsole() {
        MikuiResult result = mikui_app_run_console(app_);
        rethrowPendingCallbackException();
        checkResult(result);
    }

    /// Canonical JSON snapshot of the current tree — what the parity
    /// tests compare against the Rust reference.
    std::string snapshotJson() const {
        char* raw = mikui_app_snapshot_json(app_);
        if (!raw) {
            throw MikuiException(MIKUI_RUNTIME_ERROR, "snapshot returned null");
        }
        std::string s(raw);
        mikui_free_error_message(raw);
        return s;
    }

    /// Library version.
    static std::string version() { return std::string(mikui_version()); }

private:
    void checkResult(const MikuiResult& result) {
        if (result.code != MIKUI_SUCCESS) {
            std::string message = result.message ? result.message : "Unknown error";
            if (result.message) {
                mikui_free_error_message(const_cast<char*>(result.message));
            }
            throw MikuiException(result.code, message);
        }
    }

    /// A registered callable plus a back-pointer to the owning `App`, so
    /// `trampoline` — a bare C function pointer with no capture — has
    /// somewhere to stash an exception it catches.
    struct CallbackEntry {
        App* app;
        std::function<void()> fn;
    };

    /// Moving an `App` moves `callbacks_` (a vector of `unique_ptr`s, so
    /// each `CallbackEntry`'s address — the `user_data` already handed to
    /// `mikui_app_register_callback` — stays valid), but every entry's
    /// `app` back-pointer still targets the old `App` object's address.
    /// Re-point them at `this` after each move so `trampoline` stashes a
    /// thrown exception on the `App` instance actually still alive.
    void rebindCallbackOwners() {
        for (auto& entry : callbacks_) {
            entry->app = this;
        }
    }

    /// Rethrow a callback exception `trampoline` caught during the most
    /// recent `fireAction`/`runConsole` call, if any. Must be called right
    /// after that Rust call returns and before `checkResult` — a thrown
    /// callback is the real error; the `MikuiResult` the FFI call returns
    /// alongside it is `MikuiSuccess` (Rust has no idea the callback
    /// threw). If more than one callback throws during a single
    /// `runConsole()` session (which can run many actions before
    /// returning), only the most recent exception survives to be
    /// rethrown here — same best-effort tradeoff the Rust side's own
    /// panic-recovery path (`ffi_guard`) makes for Rust panics.
    void rethrowPendingCallbackException() {
        if (pending_exception_) {
            std::exception_ptr ex = std::move(pending_exception_);
            pending_exception_ = nullptr;
            std::rethrow_exception(ex);
        }
    }

    static void trampoline(void* user_data) {
        // `user_data` is the `CallbackEntry*` `registerCallback` handed to
        // `mikui_app_register_callback` — the same pointer this `App`
        // instance still owns in `callbacks_`.
        auto* entry = static_cast<CallbackEntry*>(user_data);
        if (!entry || !entry->fn) {
            return;
        }
        try {
            entry->fn();
        } catch (...) {
            // A C++ exception must never unwind across this `extern "C"`
            // boundary into Rust — Rust cannot catch a foreign exception
            // and the process aborts. Capture it instead; the next
            // `fireAction`/`runConsole` return rethrows it on the C++
            // side via `rethrowPendingCallbackException`.
            entry->app->pending_exception_ = std::current_exception();
        }
    }

    MikuiApp* app_;
    std::vector<std::unique_ptr<CallbackEntry>> callbacks_;
    std::exception_ptr pending_exception_;
};

/// Convenience factory, equivalent to `std::make_unique<App>()`. `App`
/// itself is the RAII type — its constructor/destructor manage the
/// underlying `MikuiApp*` regardless of whether an instance lives on the
/// stack or behind this factory's `unique_ptr`; `createApp()` just matches
/// the heap-allocated, pointer-based ownership style every binding example
/// already uses (#562).
inline std::unique_ptr<App> createApp() { return std::make_unique<App>(); }

} // namespace mikui
