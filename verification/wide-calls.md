# VR4300 and R5900 call checks

[Public contract](../reference/analysis/wide-calls.md) · [Contract stream](contracts.md) · [Kani groups](README.md#run-the-checks)

## Concrete model

Run `verification/check.sh contracts`. The [Lean model](lean/Proofs/WideCalls.lean)
starts from concrete register bits and byte ownership. It proves when SW/LW
restores a whole scalar, which bits are sufficient for an EE return, and
which half of an EE GPR a link or scalar reload changes. The byte theorem
allows any contents in the child's writable area and constructs a
counterexample when a save starts there. A separate theorem covers
logical copies, addition by zero and sign extension for every 64-bit input.

The [inputs](lean/ContractInputs/WideCalls.lean) select outcomes from these
rules and explicit caller obligations. The [receiver](compare/contracts/wide_calls.rs)
constructs programs from hand-encoded words, decodes at the placed PC and
calls the public verifier. It independently enumerates all row keys. The
VR4300 cases use both FR profiles. The EE-only cases include upper-half
obligations and quadword accesses.

| Row | Vary | Expected observation | Count |
| --- | --- | --- | ---: |
| `wide-save` | Spill size, offset, last writable byte, word input and postcondition | Return and preservation | 1,600 |
| `wide-halves` | SD or SQ, child upper guarantee, writable bytes and promised halves | Scalar, upper or both | 72 |
| `wide-slot` | Source alias, slot reuse, argument, corrupted link | Sampled JALR target and post-slot interface | 72 |
| `wide-depth` | Call-slot adjustment, alignment and short release | Site depth and nested peak, or rejection | 60 |
| `wide-reload` | Single-byte overwrite, reload offset, width and extension | Which original bits still suffice | 300 |
| `wide-join` | Taken-only write, independent other arm and interval endpoints | Both paths meet the result range | 144 |
| `wide-copy` | OR, ADDU, ADDIU, SLL, input premise and requested guarantee | Entry identity or a sign-extended argument | 48 |

For an independent fault control, work on an isolated source copy.
In [the transfer](../crates/program-analysis/src/calls/wide/frame.rs),
compare **both** JALR addresses modulo 2³² for VR4300. The unequal-high
case must fail in `wide-slot`. Separately, use PC + 4 for both writing
and checking the link. An argument copied from r31 in the slot must
disagree with the independently specified PC + 8. A build failure cannot
establish either sensitivity. Restore the unchanged source and require the
whole stream to agree.

## Symbolic Rust checks

Run `verification/check.sh kani profiles`. The [eleven harnesses](../crates/program-analysis/src/calls/wide/proofs.rs)
exercise the production arithmetic and register rules.

- Frame adjustment uses arbitrary u32 depth and argument count and a signed
  16-bit adjustment. Address projection uses an arbitrary 64-bit GPR.
- Check a stack operand against a concrete aligned origin, every accepted
  power-of-two alignment, sizes 1, 2, 4, 8 and 16 and every signed 16-bit displacement.
  Check each byte of a saved piece of up to eight bytes against a writable
  interval of unsigned 32-bit length. Check each byte position of a low
  subword in both byte orders. Relative starts range from −(2³²−1) to 2³²−1.
- For scalar inputs, check sign or zero extension over arbitrary u64
  intervals, a VR word reload with or without a sign-extension premise,
  and an EE JR after LW or LWU. Check combining LW and LD results and the
  bounds guaranteed after joining two arbitrary numeric intervals.
- Check simultaneous exchange of two arbitrary scalar arguments and a
  separate upper-half preservation guarantee.

The [shared nested-depth harness](../crates/program-analysis/src/calls/dependencies/proofs.rs)
runs in the `contracts` group. Kani covers individual decisions. Lean proves
the stated model laws. The finite comparisons and [VR4300](../crates/program-analysis/tests/vr4300_calls.rs)
and [EE](../crates/program-analysis/tests/r5900_calls.rs) regressions exercise
their composition. They leave general Rust-to-model equivalence, the CPU's
full instruction space and runtime placement outside the claim.
