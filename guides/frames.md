# Verify one stack frame

[API guide](../API.md) · [Frame proof](../reference/analysis/frames.md) · [Function sets](calls.md)

Use `program_analysis::frames` for one closed listing. A direct call
requires an independent assumption for its target and return convention.
Check the other body separately or [close the set of calls](#bound-nested-calls). To verify sets of scalar
MIPS or SuperH functions together use [calls](calls.md).

## ARM and Thumb

For ARM code at `0x1000` in IRQ mode, the listing below pushes R4 and LR,
calls an external function at `0x2000` and restores R4 and PC. The function
must return to an ARM caller using its incoming LR. R4 may be volatile
in the callee.

```rust
use arm7tdmi::{AnalysisPoint, ExecutionState::Arm, ProcessorMode::Irq, Register};
use program_analysis::frames::{Call, Contract, arm::verify_arm7};

let code = [(0x1000, 0xe92d4010u32), (0x1004, 0xeb0003fd), (0x1008, 0xe8bd8010)]
    .map(|(pc, word)| (pc, arm7tdmi::decode_arm_bytes(&word.to_le_bytes()).unwrap()));
let calls = [Call {
    input: 1, target: AnalysisPoint::arm(0x2000, Irq), returns: Arm, preserves: &[],
}];
let proof = verify_arm7(&code, AnalysisPoint::arm(0x1000, Irq), &Contract {
    alignment: 8, returns: Arm, preserves: &[Register::new(4)?], calls: &calls,
})?;
assert_eq!(proof.peak, 8);
```

Use `verify_thumb7` with the other ARM7TDMI instruction type.
The `arm946e-s` feature adds `verify_arm946` and `verify_thumb946`.
[These examples](../crates/program-analysis/tests/arm_frames.rs)
include direct BLX in both directions, stack-relative word saves and
returns through another register.

## MC68000

Use `frames::m68000::verify` with a user or supervisor
`m68000::AnalysisPoint`, a minimum alignment of 2, and `()` as the
return convention for the routine and its direct calls. List
`Register::Data` and `Register::Address` values to preserve. The
[MC68000 examples](../crates/program-analysis/tests/m68000_frames.rs)
pair MOVEM with individual MOVE.L instructions. LINK A6 requires the
callee to preserve A6 if UNLK relies on it. A frame with a saved
four-byte A6, sixteen local bytes and a JSR has a local peak of 24 bytes.

For a leaf with absolute MOVE operands, supply the entry A7, stack
allocation, data permissions and storage windows to
[`verify_leaf_with_memory`](../reference/analysis/frames.md#absolute-data-in-an-mc68000-leaf).
The [example](../crates/program-analysis/examples/checked_m68000_leaf.rs)
changes a single storage offset. The same permitted byte store then
overwrites the last byte of the return record.

```sh
cargo run --locked -p program-analysis --no-default-features --features m68000-core --example checked_m68000_leaf
```

## W65C816

Use `frames::w65c816::verify` with an explicit entry mode and bank.
Set `returns` to `ReturnAddressRule::Subroutine` for RTS or
`LongSubroutine` for RTL. Use the corresponding rule independently
in each JSR or JSL declaration. List `RegisterLocation` views at entry
width in both the function and call contracts. For example, at native
M8/X16, request `Accumulator(Low)` and `X(Sixteen)`. A single byte of
alignment is sufficient unless your interface requires more. The
[mode and record tests](../crates/program-analysis/tests/w65c816_frames.rs)
include an X/Y high-byte loss even though the return widths agree.

## Z80

Use `frames::z80::verify` with the entry PC and `z80::ByteRegister`
names. Set `returns` to `()` for RET and use one byte as the minimum
alignment. To protect B and C with EXX before a CALL, specify
`AlternateB` and `AlternateC` in that call's preserved registers,
then exchange back. The [Z80 examples](../crates/program-analysis/tests/z80_frames.rs)
check all choices of main or alternate bytes, including the separate
exchange of AF. List an RST site with its exact vector as the target.

## Bound nested calls

Use [`check_output`](installed-calls.md) to compare one certified routine
or the entire set behind a nested bound against the final file.

Run [checked_nested](../crates/program-analysis/examples/checked_nested.rs)
with `cargo run --locked -p program-analysis --example checked_nested`.

1. Keep the target, preservation and return declarations on each call.
   Check each listing with `frames::z80::certify`, `m68000::certify`,
   `w65c816::certify`, or the appropriate `arm::certify_arm7`,
   `certify_thumb7`, `certify_arm946` or `certify_thumb946`.
2. Pass all bodies to `frames::verify_calls(&routines)`. The input
   order defines routine indices. Every call must resolve inside the set.
3. Compare `bounds.peak(entry_index)` with the bytes **below** the
   entry stack pointer. Reserve the initial return record separately.
   Use `bounds.chain(entry_index)` to inspect a maximizing call path.

See [the exact contract](../reference/analysis/frames.md#nested-calls)
for alignment, limits and treatment of recursion.
