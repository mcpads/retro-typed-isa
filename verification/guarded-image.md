# Executing accesses in a protected image

## Specification

Supply a fixed inventory, an entry point, register facts, and logical
read and write permissions. For each possible arrival that executes an
instruction, require permission for every operand. An unknown condition
cannot excuse a possible store. A skipped instruction contributes no
operands. This distinction changes data obligations only. The original
graph still determines the structural exits and inventory indices.

Even a single executing store must preserve **every** instruction and
declared word, including those outside the graph. Each overlapping region
must authorize the entire write through a single exception. A mapped
image also requires an unambiguous storage identity for each written byte
and rejects protected aliases. A logical exception has no effect through
another view. The caller establishes stable code, mappings and any
external effects.

## Independent examples

- [ARM DDI 0084D §§4.2 and 4.12](https://iitd-plos.github.io/col718/ref/arm-instructionset.pdf#page=43).
  Compare r0 against zero. SWPNE r2,r3,[r1] has no memory effect at
  r0 = 0. Otherwise it reads a word then writes a word. For r1 = 0x200
  the last byte is 0x203. Give this byte the storage identity of 0x183
  in an unreachable instruction. With r0 nonzero or unknown, deny the
  write at operand 1. If the last byte has no translation, deny the
  same operand for a gap.
- [ARM data processing](https://iitd-plos.github.io/col718/ref/arm-instructionset.pdf#page=12).
  Following CMP r0,#0, ADDNE without S can change r1 from 0x200 to
  0x204 while retaining the decision. STREQ can write only at 0x200.
  An unconditional STR must be authorized at both addresses when r0
  is unknown.
- [SH-2 §6](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=167).
  After SETT, BT/S selects the target while the delay slot still
  executes. A slot store can corrupt the skipped fallthrough.

## Counterexample to omitting a conditional write

For the SWPNE example at a disjoint, permitted r1 = 0x200, count
**distinct** lists from `guarded().memory_cases` at the swap. A read
and write name the same four bytes but have independent permissions.

| r0 | Lists | Reads | Writes |
| --- | ---: | ---: | ---: |
| 0 | 0 | 0 | 0 |
| 1 | 1 | 1 | 1 |
| unknown | 1 | 1 | 1 |

Each count measures static obligations across the lists. If the swap
moves to an alias, the same write must still reach the image check.

See [guarded propagation](guarded-paths.md) and
[storage projection](../reference/analysis/image.md#storage-aliases).
Run the [focused checks](../crates/program-analysis/tests/guarded_image.rs)
with `cargo test --locked -p program-analysis --test guarded_image`.

## Proof boundary

The [Lean model](lean/Proofs/GuardedImage.lean) proves that a byte scan
enforces an identity disjoint from all fixed storage at every written
address. Coverage of the executing alternatives lifts this to every
operand, including both halves of a swap. The proof assumes valid
translations and the logical whole-operand policy.

[Lean cases](lean/AnalysisInputs/GuardedImage.lean) cross the three r0
inputs with four read/write permissions and four last-byte mappings.
The [public API comparison](compare/analysis/guarded_image.rs) checks
the precise failed operand, missing byte or alias. The model does not
use the implementation's window search. Run `verification/check.sh analysis`.
