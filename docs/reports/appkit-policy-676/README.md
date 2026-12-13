# AppKit activation-policy diagnosis after #811 (#676)

The original [Rosetta failure record](../appkit-attachment-676/rosetta-chrome-policy.txt)
remains unchanged. The mismatch is reproducible in native arm64 as well as
translated x86_64. This follow-up adds diagnostic tools and session qualification;
it does not repair or remove the ownership assertion. All eight existing probe
runtime source files are byte-identical to public #811 (`7794f420`). The lockfile,
dependencies, production code, material sequence and launch selection are unchanged.
No AGENTS.md was present in the checkout or its ancestors.

## What the evidence establishes

The unchanged chrome executable still sometimes observes policy Regular (0)
become Prohibited (2), with unchanged application/window/content identities.
One arm64 failure also captured 2 in a per-attachment snapshot and then read 0
during detach. These remain real failed assertions, not successful regressions.

A small Objective-C control compiled directly against the installed SDK also
observes 0 → 2 → 0 while it only pumps AppKit and reads native state. It has no
materials, attachment, Rust FFI or chrome changes. A second control reproduces
the transition without creating any window. This removes material replacement
and window/view ownership as necessary causes of the observed symptom.

The opt-in observer forwards each getter/setter result without substituting a
value. Its failed runs show the same NSApplication instance as NSApp and a live
NSWindow with `releasedWhenClosed=NO`, unchanged content and nil delegate. The
observed transitions retain one policy setter and one public process-transform
call: the existing launch-time selection of Regular. No subsequent call through
those observed entry points accompanies the mismatch. The observer changes
timing, so untouched executable runs are recorded separately.

On this installed AppKit, inspecting the arm64 getter shows that
NSApplication's policy query forwards to NSRunningApplication.currentApplication.
The [running application's policy](https://developer.apple.com/documentation/appkit/nsrunningapplication/activationpolicy)
is observable native process state, rather than a value owned by a chrome lease.
The SDK specifies that dynamic running-application properties update through
the main run loop; the driver pumps that loop while observing the child.
Supplemental public process-information observations also changed the
background-only mode bit during a transition. This is native process-state
behavior, not an Intel BOOL/rectangle-return decoding error.

The lower-level reason that this session alternates those observations is
not established. In particular, this record does not prove a specific system
service changed policy, that the running-application observation is always
current, or that unlocking the desktop cures the mismatch. No policy reset,
longer settling delay, retry, weakened assertion or ownership fix is justified
by the evidence. The intermittent policy gate remains open.

## Ownership inspection

The application is AppKit's shared singleton; the fixture never releases or
replaces it. Host owns the +1 allocated/initialized window, disables automatic
release on close, and orders out/closes/releases it after its borrowed leases.
Additional fixture windows reuse the same application without repeating launch.
Chrome owns only its allocated container, foreground and backdrop views, plus
a retained background-color snapshot. Detach removes/releases those views and
restores window properties before releasing the color. It neither owns nor
sets the application's policy. The observer and windowless control provide
runtime evidence beyond this source inspection; no observed ownership defect
has been found to fix.

## Reproduction and session qualification

```sh
python3 examples/appkit-surface-probe/tools/validate_activation_policy.py
python3 examples/appkit-surface-probe/tools/validate_activation_policy.py \
  --out target/676-policy-observation --iterations 5 \
  --observe-unavailable-session --trace
```

Use a compiler with both Darwin standard-library targets installed. Each
variant is compiled from its actual source with the standard library alone.
The public #802 control (`cdbfcb3a`) is exported from Git without changing a
checkout. Sources and compiled architecture slices are recorded. Each fresh
process finishes before the next starts; source and architecture order alternate.
There is no successful-run substitution. No Cargo or system dependency is added.

The SDK-compiled native driver records the frontmost process and the actual
child executable architecture. It asks once to activate its child after the
child's existing launch selects Regular, monitors foreground/policy through
native main-loop turns, and restores the original app only if it still owns
the handoff. A child failure retains its original exit code. A successful child
without verified foreground returns 3. Qualification also requires all 54
native chrome observations to report active/key, so late activation cannot
qualify an earlier inactive material sequence. Unqualified observation runs
are explicitly separate from isolated acceptance.

This host reports loginwindow as frontmost. Native activation requests are
rejected, and all observed chrome stages remain inactive/non-key despite
visible windows and occlusion state `0x2000`. The strict isolated attempts
therefore stop with exit 3 before launching a test child. Arm64 and Rosetta
observation runs execute actual native code but do not establish foreground
acceptance. The same applies to the idle/windowless controls. An unlocked
desktop run is still required; no synthetic activation or desktop setting
change substitutes for it.

The existing material log's `foreground stable` phrase refers to the inserted
foreground control's identity, not to application foreground ownership.

## Evidence and validation

See [validation.json](validation.json), [arm64 observations](arm64-policy.txt)
and [Rosetta observations](rosetta-policy.txt) for exact exits, source hashes,
failed assertions and native state. These transcripts preserve failures and
distinguish untouched runs from instrumented ones. Rosetta reports
`sysctl.proc_translated=1`; it is not physical Intel acceptance.

The final serial native ledger has 124 phases. Five chrome runs fail their
policy assertion: one unchanged #802 arm64 child observed through the driver,
three untouched current Rosetta runs, and one instrumented current Rosetta run.
Seventeen native idle/windowless controls report policy transitions with exit 2.
All 20 strict isolated attempts are blocked before child launch. Nineteen
successful observed children remain unqualified with driver exit 3; the failed
child retains exit 101. Two architecture/session status phases also exit 3.
The overall validator exits 1 because observed failures take priority over a
blocked qualification. Earlier exploratory failures remain in the ledger and
transcripts, including the two untouched-current arm64 failures.

The new Objective-C tools compile against actual SDK headers on both
architectures with `-Wall -Wextra -Werror`, without debug information. Only the
observer permits deprecation diagnostics for the historical public Carbon
process-transform entry it observes; it does not propose that API for the
backend. The existing actual SDK audits separately pass 69 chrome/material,
35 shared host/surface and 43 text signatures, plus 17 installed callback
encodings, on both architectures. Existing runtime ABI handling is untouched.

The locked offline package-aware matrix uses a task-scoped compatible cache
clone, two Cargo jobs, no incremental output and debug information disabled in
dev/test/release profiles. Heavy phases run sequentially within this task and
stop if free disk falls below 15 GiB. No shared build cache, global configuration or
another owner's build gate is modified. Detailed matrix results and remaining
baseline diagnostics are recorded in the ledger.

The matrix completes all 99 phases, with 98 passes. Workspace all-target tests,
build, strict Clippy, release build and strict no-dependency rustdoc pass, as do
the separated console/web/native showcases, Python and compatible feature
suites. Workspace tests pass 3,462 cases with five existing ignores; doctests
pass eleven with eight existing ignores. Optional WGPU all-feature strict
Clippy fails. A separate unchanged #811 export produces the exact same 29
normalized diagnostic records across eleven unchanged files with the same
compiler, flags and scoped target. See [baseline-comparison.json](baseline-comparison.json).
No renderer fix or lint suppression is included. Minimum measured matrix disk
headroom is 35.9 GiB. These native checks do not establish browser execution or
Python extension packaging.

Presentation is independent: #811's exact host mode observed `Occluded` for all
nine actual surfaces on each architecture. This follow-up does not rerun or
claim successful Metal presentation. Physical input, IME delivery, Retina,
visible materials, physical Intel and production adoption remain open. The
accessibility owner work in #605 and rendering work remain independent. No
commit, push or public issue edit is made by this validation.
