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

- [Using the API](API.md) walks through dependency setup, runnable examples and diagnostics.
- [Selecting CPU profiles](API.md#select-cpu-profiles-for-program-analysis) shows how to build `program-analysis` for one or more CPUs. The default includes all profiles.
- [Design principles](DESIGN.md) explain project scope, layer ownership and criteria for completeness.
- [Typed ISA protocol](ISA.md) defines the byte, placement and final-write contracts.
- [Static semantics protocol](SEMANTICS.md) defines instruction effects and the checks built on them.
- [CPU profile semantics](PROFILE_SEMANTICS.md) describes how each CPU implements the common rules.
- [Contributing](CONTRIBUTING.md) explains implementation and review requirements.

## Crates

| Purpose | Cargo packages |
| --- | --- |
| CPU profiles | `w65c816`, `psx-r3000a`, `huc6280`, `rp2a03`, `sh2`, `z80`, `sh4`, `m68000`, `v30`, `v30mz`, `sm83`, `v810`, `arm7tdmi`, `arm946e-s`, `tlcs900h`, `vr4300`, `powerpc-gekko-750cl`, `i386`, `allegrex`, `r5900` |
| Shared protocol | `typed-isa-core` |
| Register values, path checks and call contracts | `program-analysis` |
| Inline patch preflight | `checked-replacement` |
| Call hooks and relocation | `checked-trampoline` |
| Final-byte verification | `expected-write` |

The workspace requires Rust 1.88 or newer. Cargo registry publishing is currently disabled.
See the [profile type index](API.md#choose-a-profile-type) for the Rust
import paths and register analysis support.

## Analyzing placed instructions

The API guide includes [dependency setup](API.md#use-the-crates-in-another-project)
and [instructions for building the local API reference](API.md#find-signatures-and-run-the-examples).
To decode one branch, encode it again and inspect its two destinations,
run this from the workspace root.

```sh
cargo run --locked -p sm83 --example placed_instruction
```

| Question | Start here |
| --- | --- |
| How do I decode, encode or assemble at a CPU address? | [`TypedIsa` and `StaticSemantics`](API.md#decode-one-instruction), [placement and labels](API.md#place-code-and-declare-inputs) |
| Which instructions are reachable and which writes feed a read? | [`FlowGraph` and `RegisterAnalysis`](API.md#control-flow-and-registers) |
| Does every path satisfy my conditions? | [Path checks and register values](API.md#check-every-path) |
| Does an access hit the intended field with the required alignment? | [Effective addresses and bounds](API.md#addresses-and-bounds) |
| Can two strided fields share a byte? | [Strided fields](API.md#check-strided-fields) |
| Can a reachable instruction touch protected bytes? | [Memory permissions](API.md#check-memory-permissions) |
| Can a store overwrite code or a literal that the analysis relied on? | [Image protection](API.md#protect-code-and-literals) |
| What does a call preserve or overwrite? | [Calls and stack frames](API.md#calls-and-stack-frames) |
| Are the required bytes written on each path? | [Write obligations and conditional outputs](API.md#required-writes-and-byte-routes) |
| Does an SM83 loop fill, copy or pack the expected bytes? | [Buffer checks](API.md#sm83-buffer-checks) |
| Can a tag follow a gap, and which bytes does the copy replace? | [Padded prefixes and byte mappings](API.md#padded-prefixes-and-byte-mappings) |
| Does an SM83 validator accept the right 16-bit codes and padding? | [Word checks](API.md#sm83-word-checks) |
| Do several loops fill exactly the allocated regions and preserve gaps? | [Counted stores through DE](API.md#counted-stores-through-de) |
| Which branch consumes a loaded or updated word? | [Field checks and SuperH routes](API.md#object-fields-and-superh-routes) |
| Does a branch include equality or compare two loaded values with the wrong sign? | [Comparisons between loads](API.md#compare-two-superh-loads) |
| Which address does an SH-2 signature check select? What value reaches a word store? | [Longword choices and word stores](API.md#sh-2-longword-choices-and-word-stores) |
| Which loads supply SH-4 call arguments and converted fields? | [SH-4 call setup](API.md#sh-4-call-setup) |
| Which constant bits must reach each field before a call? | [SH-4 constant fields](API.md#sh-4-constant-fields) |
| How do I verify an indirect call or a jump table? | [Callbacks and jump tables](API.md#callbacks-and-jump-tables) |

## Checking a patch before writing

Choose an [inline replacement or call hook](API.md#inline-replacements-and-call-hooks)
for the affected instructions. Then use a [write plan](API.md#checking-a-patch-before-writing)
to verify the original image, the mapping of code and data to file offsets
and the final output. The [V30 replacement](crates/checked-replacement/examples/v30_inline.rs)
and [PSX hook](crates/checked-trampoline/examples/psx_hook.rs) examples
show the two stages together.

## License

MIT License. See [LICENSE](LICENSE).
