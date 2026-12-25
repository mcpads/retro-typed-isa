# Checking a patch before writing

[API guide](../API.md) · [Replacements and hooks](../reference/hooks.md#inline-replacement) · [Final writes](../reference/writes.md#final-write-boundary)

Keep the original image, proposed write ranges, typed programs and
address mapping together. Verify instruction changes with the appropriate
[replacement or hook check](#inline-replacements-and-call-hooks), then
bind code and data to one write plan. Reopen the produced bytes for an
independent audit if the patch passes through another writer.

For a fixed-size image, use [`FixedImagePlan`](../reference/writes.md#instruction-sources-and-fixed-images)
to check code, data, metadata and retained bytes together. Supply an
independent typed assembly and map each instruction byte to its file offset.
The plan checks the original bytes before writing. Its `audit` method also
accepts output built by another tool.

When a memory check relies on the installed instructions or literal words,
[compare those bytes to the same output](image.md#compare-the-installed-bytes).

For an existing `WritePlan`, `TypedSources` can bind several code writes to
one region. Enable the `expected-write` feature of `w65c816` to use
[`bind_program_writes`](../crates/w65c816/src/writes.rs). The
[W65C816 example](../crates/expected-write/examples/w65c816_runs.rs) grows an
image and binds the entire routine using the accumulator and index widths
recorded by the assembler.

```sh
cargo run --locked -p expected-write --example w65c816_runs
```

If your generator already keeps an assembly catalog and a complete plan,
[`mapped_verifier`](../reference/writes.md#source-resolution-and-audit) can borrow the typed
instructions by source ID. Supply the target's address mapping to check
every instruction byte against its destination during application and audit.

## Inline replacements and call hooks

Use `checked_replacement::InlineReplacement::check` for a straight-line
edit. For a transfer to a separate body, start with
`checked_trampoline::Hook::check` on a supported call profile. Review the
displaced instructions, return path, memory permissions and stack budget
before authorizing either write.

The [inline replacement policy](../reference/hooks.md#inline-replacement) covers equal-size
straight-line code. Its scope depends on the code ranges, entry points,
address mapping and protected storage supplied by the patch generator.

The [V30 example](../crates/checked-replacement/examples/v30_inline.rs) changes
one glyph width in a synthetic image. It checks the input, a retained branch,
a protected register and a segmented data reference before handing the
validated bytes and original typed assembly to `expected-write`.

```sh
cargo run --locked -p checked-replacement --example v30_inline
```

The [call hook example](../crates/checked-trampoline/examples/v30_hook.rs)
sets a column count, replays a displaced width assignment and returns.
It submits the call and body to one write plan. See the [relocation and
hook policy](../reference/hooks.md#relocation-and-call-hooks) for supported forms and
required evidence.

```sh
cargo run --locked -p checked-trampoline --example v30_hook
```

The [PSX example](../crates/checked-trampoline/examples/psx_hook.rs) saves RA,
calls across jump regions and [checks both writes](../reference/hooks.md#verifying-both-writes)
with independent CPU and file address mappings.

```sh
cargo run --locked -p checked-trampoline --example psx_hook
```

Use [recording comparison](../reference/hooks.md#comparing-recorded-hook-runs) to check
external observations of V30, native W65C816, SH-2 and PSX R3000A hooks.
The [stack tests](../crates/checked-trampoline/tests/trace.rs) and
[delay and memory tests](../crates/checked-trampoline/tests/recordings.rs)
show the required inputs and rejection cases.
