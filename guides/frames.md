# Verify one stack frame

[API guide](../API.md) · [Frame proof](../reference/analysis/frames.md) · [Function sets](calls.md)

Use `program_analysis::frames` for one closed listing. A direct call
requires an independent assumption for its target and return convention.
The consumer checks the other body separately. To verify sets of scalar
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
