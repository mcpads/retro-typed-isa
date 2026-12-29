# Repeated byte operations

[Using the API](../reference/analysis/repeats.md) · [Analysis comparisons](analysis.md)

## Architectural inputs

- [Zilog UM008011-0816](https://www.shop-tes.com/content/Reference/Z80%20CPU%20User%20Manual%20%28UM008011-0816%29.pdf),
  pp. 132–143. The updated BC terminates LDIR and LDDR at zero.
  CPIR and CPDR also stop on a match. Addresses move even on the last step.
- [W65C816S §§3.5.9, 7.8.3.2, 7.18 and Table 5-7](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf)
  and [Programming the 65816, block moves](https://wiki.superfamicom.org/uploads/assembly-programming-manual-for-w65c816.pdf#page=87).
  Full C counts down to $FFFF. X and Y are separate offsets. Operand byte
  one is the destination bank. The next is the source bank.
- [Hudson software manual](https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf),
  instruction summary, special format 3 and TAI/TDD/TIA/TII/TIN pages.
  TII's detail text and diagram conflict. Use INC ← INC from the summary,
  corroborated by the [HuC6280 instruction table](https://github.com/pce-devel/huc/wiki/HuC6280-Instruction-Set#tii---transfer-increment-increment).
  Compare three bytes to distinguish two increments from alternation.
  The Y, A, X pushes and X, A, Y pulls wrap in the stack page.

## Evidence

- [Lean](lean/Proofs/Repeat.lean) proves the first terminal counter value,
  the exact possible lengths and necessary permissions for data-independent
  comparisons. A step-by-step recurrence gives the indexed address.
  A memory updated one byte at a time still returns the original source
  byte if no prior payload write touched it. For this lemma the initial
  memory follows any scratch saves. The stack theorem pairs each save with
  its later pull by address alone.
- `verification/check.sh analysis` compares 5,951 [Lean rows](lean/AnalysisInputs/Repeats.lean)
  with [decoded Rust inputs](compare/analysis/repeats.rs). There are 484
  Z80, 2,442 W65C816 and 3,025 HuC6280 cases. Every row compares both count
  bounds, selected iterations and possible exits including out-of-range
  inputs. For up to five iterations, compare the entire ordered trace,
  prior writes found by examining the prefix and sorted unique payload
  bytes. The Rust receiver also rejects high bytes on eight-bit indices.
- `verification/check.sh kani analysis` includes [symbolic Rust checks](../crates/program-analysis/src/memory/block/proofs.rs).
  Independent signed arithmetic checks address progression and counters
  for arbitrary entry words and indices. For each ring and motion a
  candidate byte is covered exactly when it has a visit within the count.
  Every returned first visit reaches that byte and is no later than an
  arbitrary visit to it. A two-byte CPIR checks the conditional permission
  failure through the public API. These checks do not unroll a 65,536-byte
  copy or prove all interacting stack and payload histories.
- [Concrete tests](../crates/program-analysis/tests/block_transfers.rs)
  include denied last bytes, stack corruption and forward versus backward
  overlap. Run `cargo test --locked -p program-analysis --all-features --test block_transfers`.
