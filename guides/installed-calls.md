# Check the installed functions

[Call contracts](calls.md) · [Stack certificates](certificates.md) · [Installed images](image.md)

A caller and two versions of a callee can satisfy the same contract.
Use `check_output` on the proof you intend to rely on. It retains the
original instructions, including the profile selected at each program
point. It needs only a snapshot and a mapping from each CPU byte to its
file position.

## Compare a caller and a callee

The [PSX example](../crates/program-analysis/examples/checked_calls.rs)
puts the caller at CPU address 0 and the callee at `0x100`. The file
stores the 40-byte caller immediately before the 16-byte callee.

```rust
let locate = |a: u32| match a {
    0..=39 => Some(a as usize),
    0x100..=0x10f => Some(40 + (a - 0x100) as usize),
    _ => None,
};
proof.check_output(&file, locate)?;
```

A shift by one maps the argument range 0 through 15 to 0 through 7.
A shift by two also satisfies that bound. Its encoding differs at CPU
address `0x104`, file offset 44. The original proof requires `0x42` there
and rejects `0x82`.

```sh
cargo run --locked -p program-analysis --no-default-features --features psx-r3000a --example checked_calls
```

## Choose the proof

All rows use `check_output(&file, locate)`. The closure returns
`Option<usize>`. Use `None` if the position is unknown.

| Holder | Mapping input | Included bytes |
| --- | --- | --- |
| `calls::Proof` | `u32` | Every PSX, Allegrex, SH-2 or SH-4 definition and delay slot, plus all declared immutable longwords |
| `calls::wide::Proof` | `u64` for VR4300, `u32` for R5900 | Every definition and slot, with all PC bits |
| `calls::sm83::Proof` | `u16` in the selected bank | Original instructions, including conditional returns |
| `frames::Routine` | `u32` bus address | One certified ARM, Thumb, MC68000, W65C816 or Z80 routine |
| `frames::StackBounds` | `u32` bus address | All routines supplied to `verify_calls` or `CallCertificate::check` |

Use `word_proof.graph` or `region_proof.graph` for the contained function
graph. The check applies to that graph. It cannot associate separately
moved observations with a graph. For a frame, call the profile's
`certify` function to retain the instructions. A standalone local stack
summary has no byte inventory. MC68000 uses the original PC to encode and
the low 24 bus bits to locate the output. W65C816 retains bank bits and
the width established on reaching each instruction.

## Read a failure

The error type is `memory::OutputError<A>`, where `A` is the mapping
input in the table. The default `u32` keeps prepared image signatures
unchanged. When constructing an error on its own without an address
or a result type, specify the type, for example
`let empty: OutputError = OutputError::Empty;`.

Every byte needs its own file position, including bytes of uncalled
definitions and unused literals. Positions may be discontinuous. Reuse
fails even if both values are equal. Instruction numbers in
`memory::OutputError` follow input order across the supplied bodies,
skipping declarations without code. An encoding must decode to the
original typed instruction with exactly the same extent. A typed alias
can therefore pass the call policy but fail installation with `Decode`.

Supply an independent, stable map. Check the final snapshot again after
any further write. A successful comparison leaves external implementations,
synthetic continuation markers, mutable data, separately supplied tables
and runtime bank selection outside its scope. Use the [image checks](image.md)
for the original file, storage aliases and write permissions. An installed
literal still needs protection against runtime writes.
