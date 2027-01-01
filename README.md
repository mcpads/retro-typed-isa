# Retro Typed ISA

Rust libraries for safely analyzing and generating executable code in retro-game patch tools.

Each CPU profile provides typed instructions and operands, decoding,
encoding, checked assembly and `StaticSemantics`. Use `program-analysis`
for register values and routine contracts on supported profiles, and
`expected-write` for the final bytes. Instruction execution and simulation
are outside the project scope.

Each profile has source-derived coverage checks for encoding and static
semantics. Completeness applies to the declared profile and capability.
It excludes timing, device behavior, undocumented extensions and related
processors outside that profile.

## Documentation

Start with [the API guide](API.md) for runnable examples and diagnostics.
To use the crates in your own tool, [set up a Cargo project](guides/setup.md)
and [select CPU features](guides/setup.md#select-cpu-profiles-for-program-analysis)
for `program-analysis`. The [profile table](guides/setup.md#choose-a-profile-type)
lists the default and opt-in features and their register types.

| Question | Reference |
| --- | --- |
| What belongs in this library? | [Design principles](DESIGN.md) |
| How are instructions encoded, placed and patched? | [Typed ISA protocol](ISA.md) |
| What can a static check establish? | [Static semantics and program analysis](SEMANTICS.md) |
| Which modes and context does each CPU require? | [CPU profile matrix](PROFILE_SEMANTICS.md#profile-matrix) |
| Which instruction fields and modes are tested together? | [Encoding coverage](verification/modes.md) and [variable lengths](verification/operands.md) |
| How are the analysis algorithms verified? | [Lean proofs, Rust comparisons and Kani](verification/README.md) |
| How do I add or change a profile? | [Contributing](CONTRIBUTING.md) |
| Which branch should I use? | [Branches, tags and releases](guides/releasing.md) |

## Crates

| Purpose | Cargo packages |
| --- | --- |
| CPU profiles | [Packages and Rust types](guides/setup.md#choose-a-profile-type) |
| Shared protocol | `typed-isa-core` |
| Register values, path checks and call contracts | `program-analysis` |
| Inline patch preflight | `checked-replacement` |
| Call hooks and relocation | `checked-trampoline` |
| Final-byte verification | `expected-write` |

The workspace requires Rust 1.88 or newer. Use a [Git tag](guides/setup.md#git-tag)
for all related crates. See [releases and compatibility](RELEASES.md).
Cargo registry publishing is disabled. Build the
[local API reference](guides/setup.md#find-signatures-and-run-the-examples)
for signatures and trait implementations.

## Analyzing placed instructions

Run this example from the workspace root. It uses [`TypedIsa` and `StaticSemantics`](API.md#decode-one-instruction)
to decode a branch, encode it again and inspect both destinations.

```sh
cargo run --locked -p sm83 --example placed_instruction
```

Once you [place a routine](guides/analysis.md#place-code-and-declare-inputs),
use [`FlowGraph` and `RegisterAnalysis`](guides/analysis.md#control-flow-and-registers)
to identify reachable instructions and the writes that can supply a read.
Then check [paths](guides/analysis.md#check-every-path),
[memory accesses](guides/memory.md#check-memory-permissions) or
[call contracts](guides/calls.md#calls-and-stack-frames). The [task index](API.md#choose-a-task)
also covers SM83 buffers, SuperH fields, callbacks and jump tables.

## Checking a patch before writing

Choose an [inline replacement or call hook](guides/patching.md#inline-replacements-and-call-hooks)
for the affected instructions. Then use a [write plan](guides/patching.md#checking-a-patch-before-writing)
to verify the original image, the mapping of code and data to file offsets
and the final output. The [V30 replacement](crates/checked-replacement/examples/v30_inline.rs)
and [PSX hook](crates/checked-trampoline/examples/psx_hook.rs) examples
show the two stages together.

For code checked with `program-analysis`, [verify the installed image](guides/image.md)
against the same instructions and literal words. The SH-4 example also
checks two independent entry points under an explicit storage map.

## License

MIT License. See [LICENSE](LICENSE).
