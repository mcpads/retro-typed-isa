# Retro Typed ISA

Rust libraries for safely analyzing and generating executable code in retro-game patch tools.

Each CPU profile is an independent crate with typed instructions and operands, byte decoding and encoding, placement-aware checked assembly, and the common `StaticSemantics` interface. The workspace also contains the CPU-independent `expected-write` final-byte verifier. Instruction execution and simulation are outside the project scope.

Every listed exact profile has source-derived encoding and semantic coverage gates. “Complete” in this repository is always capability- and profile-qualified: it covers the declared instruction profile, not timing, device behavior, undocumented extensions, or every processor in a wider architecture family.

## Documentation

Read the documents that own the relevant decision:

- [Design principles](DESIGN.md): project purpose, authority, layer ownership, completeness, and congruence.
- [Typed ISA protocol](ISA.md): common byte, code-location, classification, placement, and final-write boundaries.
- [Static semantics protocol](SEMANTICS.md): the implemented common vocabulary for static instruction meaning and its admission gate.
- [CPU profile semantics](PROFILE_SEMANTICS.md): application of that vocabulary to every supported profile.
- [Contributing](CONTRIBUTING.md): implementation and review requirements.

## Crates

- CPU profiles: `w65c816`, `psx-r3000a`, `huc6280`, `rp2a03`, `sh2`, `z80`, `sh4`, `m68000`, `v30`, `v30mz`, `sm83`, `v810`, `arm7tdmi`, `arm946e-s`, `tlcs900h`, `vr4300`, `powerpc-gekko-750cl`, `i386`, `allegrex`, `r5900`
- Shared protocol: `typed-isa-core`
- Reaching definitions and constants: `program-analysis`
- Inline patch preflight: `checked-replacement`
- Call hooks and relocation: `checked-trampoline`
- Final-byte verification: `expected-write`

The workspace requires Rust 1.88 or newer. Cargo registry publishing is currently disabled.

## Analyzing placed instructions

Use `StaticSemantics::analyze_sequence` with each instruction's architectural
address and required context. The [sequence analysis](SEMANTICS.md#sequence-analysis)
reports basic blocks, control destinations, storage accesses and references.
The [Z80 example](crates/z80/src/lib.rs) shows how to find an internal branch.
For W65C816, `AssembledProgram::analyze()` uses the mode recorded for each
instruction during assembly.

Use [FlowGraph](SEMANTICS.md#entry-propagation-and-liveness) to derive
reachable points from a known entry and query live registers on branches
and loops. The [register analysis](SEMANTICS.md#register-analysis) tracks
which writes reach each read. Inspect both sides of an instruction before
merging different branch values. The [PSX example](crates/program-analysis/src/lib.rs)
shows a load in a branch slot. Tests illustrate
[SM83 register pairs](crates/program-analysis/tests/sm83.rs),
[ARM immediates and predication](crates/program-analysis/tests/arm.rs) and
[Thumb literal loads](crates/program-analysis/tests/thumb.rs) on ARM7TDMI
and ARM946E-S.

```sh
cargo test -p program-analysis --doc
```

These examples show how to check placed code without a ROM. The
[SM83 example](crates/program-analysis/examples/checked_sm83.rs) follows
two paths to a call and catches a change to L on just one path. The
[Thumb example](crates/program-analysis/examples/checked_thumb.rs) reads
a literal from the image and checks the exact BX destination, including
the instruction state. The [Allegrex example](crates/program-analysis/examples/checked_allegrex.rs)
binds two entry registers, follows a product through LO and checks a table's
end offset after the call's delay slot.

```sh
cargo run -p program-analysis --example checked_sm83
cargo run -p program-analysis --example checked_thumb
cargo run -p program-analysis --example checked_allegrex
```

For a whole routine, [check every path](SEMANTICS.md#checking-every-path-through-a-routine)
with `FlowGraph::verify_paths`. Specify the state that must agree at joins,
the effects of allowed external calls and the exact exit conditions.
`program_analysis::verify_ready_paths` also rejects early uses of delayed
register results. The [link preservation example](crates/program-analysis/examples/checked_paths.rs)
checks a conditional call, then removes the restore on just one path.

```sh
cargo run -p program-analysis --example checked_paths
```

To check addresses and call arguments, use
[`verify_value_paths`](SEMANTICS.md#values-and-byte-ranges-on-checked-paths).
Read the register values before a store or after a call's delay slot.
Track ordering and counts in your own path state. The
[table example](crates/program-analysis/examples/checked_table.rs) checks a
store for every possible input index. It then widens the mask and moves
the field past the last record to show two rejected programs.

```sh
cargo run -p program-analysis --example checked_table
```

For [data alignment](SEMANTICS.md#data-alignment-at-a-known-instruction),
check the effective addresses of SH-2 and SH-4 reads and writes, or
provide an explicit alignment for a strided layout or a register-relative
[ARM or Thumb scalar transfer](crates/program-analysis/tests/arm_offsets.rs). To check
[object bounds](SEMANTICS.md#bounds-of-declared-data-objects), declare the
expected tables independently and verify pointers, counts, individual
record accesses and disjoint allocations. The
[SH-4 example](crates/program-analysis/examples/checked_alignment.rs)
follows a pointer through a correctly placed literal and rejects a
misaligned load and two aligned loads that read the wrong record.

```sh
cargo run -p program-analysis --example checked_alignment
```

To [check a set of functions](SEMANTICS.md#function-contracts-across-calls),
declare the inputs, preserved registers, results and writable argument
area for each body. The PSX, SH-2 and SH-4 policies check the link, stack and
registers across nested calls, including declared indirect targets. The
[SH-4 tests](crates/program-analysis/tests/sh4_calls.rs) also show how to
check a local register jump and a detour back to external code. The
[call example](crates/program-analysis/examples/checked_calls.rs) proves a
bounded result and the peak nested depth, then moves a saved return address
into the callee's writable argument area.

```sh
cargo run -p program-analysis --example checked_calls
```

For an [SM83 call frame](SEMANTICS.md#sm83-call-frames), name the saved
bytes that a callee can replace and check the live registers on return.
The [restart example](crates/program-analysis/examples/checked_sm83_frame.rs)
shows two hooks that leave the same word on the stack. Only one restores
the register that the continuation reads immediately.

```sh
cargo run -p program-analysis --example checked_sm83_frame
```

When a handoff also requires [specific writes on every path](SEMANTICS.md#required-writes-on-checked-paths),
track the destination and value with
[`RequiredWrites`](crates/program-analysis/src/writes.rs).
For SM83, `calls::sm83::verify_with_writes` checks direct byte stores
against the same origins used by the frame proof. The
[path tests](crates/program-analysis/tests/required_writes.rs)
show how two branches can each initialize a byte once and why a store to
the wrong permitted address fails.

For [conditional SM83 outputs](SEMANTICS.md#sm83-conditional-outputs), declare
one `WriteArm` per outcome. The [arm tests](crates/program-analysis/tests/sm83_write_arms.rs)
show two branches sharing a store while requiring different byte origins,
registers and cursor changes at the handoff.

To check which path a byte selects, give the frame proof an independent
exit PC for each possible input. The [SM83 route tests](crates/program-analysis/tests/sm83_guards.rs)
cover unsigned bounds and inverted branches. The [route policy](SEMANTICS.md#sm83-byte-routes)
stops at the first exit, including a jump back to a reader.

For [counted SM83 byte copies](SEMANTICS.md#sm83-counted-byte-copies),
give `Proof::verify_byte_copies` the interval, loop heads and expected
source and destination spans. The [copy tests](crates/program-analysis/tests/sm83_copies.rs)
cover two consecutive buffers, an interior entry and cursor wrap.
For a [constant fill](SEMANTICS.md#sm83-counted-byte-fills), give
`Proof::verify_byte_fill` the expected span and byte. The
[fill tests](crates/program-analysis/tests/sm83_fills.rs) change the
count, stride, flags and setup independently.

To check [SM83 bit packing](SEMANTICS.md#sm83-packed-words), list the
PUSH sites, pairs and low bit widths in output order. The
[packing tests](crates/program-analysis/tests/sm83_packing.rs) show how
`Proof::verify_word_packing` distinguishes two live saves, follows
each bit through masks, swaps and ORs, and checks each store via DE.

To check which [object field](SEMANTICS.md#object-field-reads) supplies a register,
use `Function::with_field_reads` with the entry pointer, byte offset, load
and consuming sites. The [field tests](crates/program-analysis/tests/field_reads.rs)
show why an aligned load from a neighboring field or a register overwrite
on just one branch fails. For a [field update](SEMANTICS.md#object-field-updates),
add `Function::with_field_updates` to require the same address, register
and signed change through the [word store](crates/program-analysis/tests/field_updates.rs).

For [SuperH field routes](SEMANTICS.md#superh-field-routes), use
`Function::with_field_routes` to specify which PC each range of loaded
or updated words must reach first. The
[route tests](crates/program-analysis/tests/field_routes.rs) cover the
remaining values, signed and unsigned boundaries and a store between
comparison and branch. A mismatch reports a word and both destinations.

For [writable words and guarded callbacks](SEMANTICS.md#writable-words-and-guarded-callbacks),
declare the aligned words, their effects at each return and the interface
at each indirect site. The [callback example](crates/program-analysis/examples/guarded_callback.rs)
checks a pointer exchange and the argument passed on the nonzero branch.
It rejects an overwrite in the branch slot. The callback remains an open
dependency, so the proof gives no total stack bound.

```sh
cargo run -p program-analysis --example guarded_callback
```

For a [bounded PSX jump table](SEMANTICS.md#bounded-psx-jump-tables),
pass the guard, lookup and jump with their slots to
[`dispatch::verify_psx`](crates/program-analysis/src/dispatch.rs).
It checks the address selected by each input and compares each stored
destination with the expected row. You can check the destination blocks
separately. Ordinary flow analysis still leaves the indirect exit open.

## Checking a patch before writing

For a fixed-size image, use [`FixedImagePlan`](ISA.md#instruction-sources-and-fixed-images)
to check code, data, metadata and retained bytes together. Supply an
independent typed assembly and map each instruction byte to its file offset.
The plan checks the original bytes before writing. Its `audit` method also
accepts output built by another tool.

The [V30 example](crates/checked-replacement/examples/v30_inline.rs) changes
one glyph width in a synthetic image. It checks the input, a retained branch,
a protected register and a segmented data reference before handing the
validated bytes and original typed assembly to `expected-write`.

```sh
cargo run -p checked-replacement --example v30_inline
```

For an existing `WritePlan`, `TypedSources` can bind several code writes to
one region. Enable the `expected-write` feature of `w65c816` to use
[`bind_program_writes`](crates/w65c816/src/writes.rs). The
[W65C816 example](crates/expected-write/examples/w65c816_runs.rs) grows an
image and binds the entire routine using the accumulator and index widths
recorded by the assembler.

```sh
cargo run -p expected-write --example w65c816_runs
```

If your generator already keeps an assembly catalog and a complete plan,
[`mapped_verifier`](ISA.md#source-resolution-and-audit) can borrow the typed
instructions by source ID. Supply the target's address mapping to check
every instruction byte against its destination during application and audit.

The [inline replacement policy](ISA.md#inline-replacement) covers equal-size
straight-line code. Its scope depends on the code ranges, entry points,
address mapping and protected storage supplied by the patch generator.

The [call hook example](crates/checked-trampoline/examples/v30_hook.rs)
sets a column count, replays a displaced width assignment and returns.
It submits the call and body to one write plan. See the [relocation and
hook policy](ISA.md#relocation-and-call-hooks) for supported forms and
required evidence.

```sh
cargo run -p checked-trampoline --example v30_hook
```

The [PSX example](crates/checked-trampoline/examples/psx_hook.rs) saves RA,
calls across jump regions and [checks both writes](ISA.md#verifying-both-writes)
with independent CPU and file address mappings.

```sh
cargo run -p checked-trampoline --example psx_hook
```

Use [recording comparison](ISA.md#comparing-recorded-hook-runs) to check
external observations of V30, native W65C816, SH-2 and PSX R3000A hooks.
The [stack tests](crates/checked-trampoline/tests/trace.rs) and
[delay and memory tests](crates/checked-trampoline/tests/recordings.rs)
show the required inputs and rejection cases.

## License

MIT License. See [LICENSE](LICENSE).
