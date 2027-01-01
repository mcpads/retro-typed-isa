# Verifying the static analysis

These checks are optional for consumers. This directory has its own Cargo
workspace, lockfile and Lean project. Building the Rust libraries requires
neither Lean nor Kani. Harnesses for private functions live alongside the
[analysis](analysis-kani.md), [contract and image](contracts-kani.md), [hook](hooks.md)
and [CPU](condition-kani.md) implementations. Only
[Kani builds](https://model-checking.github.io/kani/usage.html) include them.

| Evidence | What a successful run establishes |
| --- | --- |
| [Instruction identity](identity.md) | Manual bytes decode to the named operands, and independently constructed instructions encode to those bytes. |
| [Mode and operand products](modes.md), [variable lengths](operands.md) | Cross register, mode and width fields. Check rejection of reserved bytes and impossible typed operands. |
| [Lean proofs](lean/Proofs.lean) | The stated properties hold for all inputs satisfying the hypotheses of the mathematical models. |
| [Basic comparisons](compare/main.rs), [addresses](addresses.md), [conditions](conditions.md), [assembly](assembly.md), [analysis](analysis.md), [instruction effects](effects.md), [contracts](contracts.md) and [hooks](hooks.md) | The public Rust APIs agree with the executable Lean models on the generated cases. |
| [Kani harnesses](kani/lib.rs) | The assertions hold on the Rust paths and input domains described below, including loop unwinding checks. |

For worked examples of the separation between specifications and consumers,
see [segment and page addresses](banked-memory.md), [block transfers and page certificates](page-transfers.md),
[segmented strings](segmented-strings.md), [PSX jump tables](dispatch-paths.md),
[dispatch into functions](dispatch-calls.md), [address models](operand-profiles.md),
[branch conditions](branch-conditions.md),
[stack limits, placement and tracked writes](call-obligations.md) and
[store aliases across calls](call-aliases.md).

The Lean definitions are handwritten. Only the differential checks connect
them to the Rust implementation. A successful run leaves the rest of the
implementation, interpretation of the manuals, runtime inputs, memory maps
and device behavior open. Keep the [source-based gates](../CONTRIBUTING.md#source-work)
when changing a profile.

For conditional paths, start with [profile coverage](guarded-coverage.md)
and [ARM product, Thumb branch and insertion checks](arm-results.md).
The [MIPS](mips-guards.md) and [whole-repeat](guarded-repeats.md)
checks include independent certificate challenges.

## Run the checks

Use Bash, Rust 1.88 or newer through rustup, and
[elan](https://github.com/leanprover/elan). Run the following from the
repository root. The Lean project selects [Lean 4.30.0](lean/lean-toolchain)
and uses its standard library.

```sh
verification/check.sh identity
verification/check.sh modes
verification/check.sh lean
verification/check.sh compare
verification/check.sh setup-kani
verification/check.sh kani
```

- `identity` runs the [source-based codec checks](identity.md) with Rust alone.
- `controls` runs the [31 encoder and decoder controls](controls.md#encoder-and-decoder-agreement)
  included in `identity` and `modes`.
- `modes` runs the [routine products](modes.md) with Rust in release mode.
  Run `verification/check.sh sweep` separately for the long products.
  It is excluded from `compare`, `all` and the normal CI jobs.
- `implicit sh4` compares only the SH-4 [implicit access cases](implicit.md).
  Use a single group during development. The full comparison includes them.
- `lean` builds the models, replays them with `leanchecker` and checks
  [axiom dependencies](lean/Audit.lean). Only `propext`, `Classical.choice`
  and `Quot.sound` are admitted. Proof holes and native axioms fail the check.
- `compare` runs `identity`, `modes` and `lean`, then streams [cases](lean/Cases.lean) to
  the Rust comparison tool. A dash in place of the decimal value count
  denotes an unavailable finite list. Empty lists are invalid. The receiver
  checks each [input position](compare/domain.rs) in the scheduled order
  and requires the end marker. Equal windows in distinct templates can
  occur more than once. It also runs
  the [instruction field checks](identity.md#field-models),
  [branch and PC-relative comparisons](addresses.md),
  [condition cases](conditions.md), [assembly cases](assembly.md), [analysis cases](analysis.md),
  [instruction effects](effects.md), [implicit reads and guarded writes](implicit.md),
  [contract cases](contracts.md) and [hook cases](hooks.md).
- `fields`, `addresses`, `conditions`, `assembly`, `analysis`, `effects`, `contracts` and `hooks` each run the Lean checks and their respective
  comparison alone.
- `setup-kani` installs Kani 0.69.0, its bundle and its Rust toolchain
  under the ignored `verification/.tools/`. The install needs network access
  and a [supported host](https://model-checking.github.io/kani/install-guide.html).
  The script sets the local Rust and Kani paths only for the relevant command.
  `kani` uses this installation when present and otherwise uses `cargo kani`
  and `kani` from the environment. The [arithmetic control](controls.md#arithmetic-control)
  requires the pinned versions and checks a known false assertion before each group run.
- `kani` runs all groups sequentially. To run one group use, for example,
  `verification/check.sh kani risc`. The groups are listed below.
- `verification/check.sh all` runs the Lean checks, all comparisons and
  all Kani groups after setup. [Release verification](../.github/workflows/verification.yml)
  runs the groups in separate jobs and checks formatting, Clippy, API
  compatibility and all-feature tests in the parent Rust workspace.
  [Development checks](../.github/workflows/development.yml) select a
  smaller set from the changed packages. See the
  [release guide](../guides/releasing.md) for when each workflow runs.

See [condition checks by group](condition-kani.md) for the symbolic
operand ranges that complement the public byte comparisons.

| Kani group | Coverage |
| --- | --- |
| `core` | [Caller storage](identity.md#caller-storage), [VMMUL and PS1 COP0](identity.md#field-models), [Memory](#kani-input-domains), [ARM MOV](conditions.md#arm7tdmi) and [ARM7TDMI, PS1, PSP, SH-2, SH-4, SM83, RP2A03 and W65C816](addresses.md#kani-domains) |
| `risc` | [Thumb MUL](arm-multiply.md), [comparison, MMI and VU0 fields](identity.md#field-models), [VR4300, R5900, ARM946E-S, V810, Gekko and PowerPC 750CL](risc.md) |
| `variable` | [Z80, HuC6280, TLCS-900/H, MC68000, V30 and V30MZ](variable.md) |
| `direct` | [TLCS-900/H direct24 with a second independent field](extensions.md) |
| `extensions` | [MC68000 MOVE and 80386 memory/immediate pairs](extensions.md) |
| `intel` | [80386](variable.md#v30-v30mz-and-80386) public encoders, condition inputs and private control flow |
| `assembly` | [Local control targets and incoming states](assembly.md), [path worklist](paths.md) |
| `effects` | [Register lists, stack transfers, V30MZ shift flags and SH-4 conversions](effects.md), [ARM946E-S BKPT](../crates/arm946e-s/src/semantics/effects.rs) |
| `analysis` | [Register choices, CPU memory operands, slots, frames and translation windows](analysis-kani.md#analysis) |
| `profiles` | [V810, TLCS-900/H, VR4300, R5900, Gekko, 750CL and 80386 address models](operand-profiles.md#symbolic-domains), [branch conditions](branch-conditions.md) and [VR4300 and R5900 calls](wide-calls.md) |
| `tables` | [First common byte for equal and mixed strides](analysis-kani.md#tables) |
| `contracts` | [Register facts, required writes, calls, dispatch and image ownership](contracts-kani.md), [loop bounds](loops.md) |
| `hooks` | [Replacement, relocation and hook linkage](hooks.md) |

## Memory

- [Layout](lean/Proofs/Layout.lean) and [validation](lean/Proofs/Checked.lean)
  relate the final byte and first misaligned start to a check of each element.
  The layout requires nonempty indices, positive stride and positive width.
- [Projection](lean/Proofs/Projection.lean) maps each permission to complete
  elements and each prohibition to elements touching any byte. The
  [first uncovered index](lean/Proofs/Runs.lean) respects holes and never
  grants a wide transfer by combining adjacent permissions.
- [Policy](lean/Proofs/Policy.lean) proves equality with checking each
  transfer in index order. If multiple protected regions match, the first
  region in caller order determines the reported byte.
- [Intersection](lean/Proofs/Shared.lean) proves the least byte selected by
  both progressions, including absence of a common byte. Its proof uses
  [residues](lean/Proofs/Residue.lean), [floor sums](lean/Proofs/FloorSum.lean)
  and [binary search](lean/Proofs/Search.lean). [Arithmetic](lean/Proofs/Arithmetic.lean)
  and [machine bounds](lean/Proofs/Machine.lean) cover the widened floor-sum
  loop, its projected inputs and the final address conversion.

The [Rust memory comparison](compare/memory.rs) includes the full 32-bit
extent, gaps, overlapping elements, reversed permission order and
intersections at the address limit. These are selected layouts.

## Registers and frames

The [mask](lean/Proofs/Mask.lean) and [cardinality](lean/Proofs/Cardinality.lean)
proofs cover the full image of AND at any word width for an unrestricted
input. The [finite join](lean/Proofs/Choices.lean) preserves all arriving
possibilities. The [public limit](../reference/analysis/registers.md#finite-alternatives)
of 256 is fixed in Lean. Both Rust receivers check the exported constant
separately. Loss of a finite list leaves any
separate range facts outside the model.

| Rust comparison | Domain |
| --- | --- |
| [PS1 and PSP](compare/profiles.rs) | Every immediate of `ANDI t0,a0,imm16`, plus pairs of masks on two paths with delay slots. |
| [SH-2 and SH-4](compare/profiles.rs) | Every immediate of `AND #imm,R0`. SH-4 uses PR=0, SZ=0 and both general register banks. |
| [ARM7TDMI](compare/arm.rs) | All 4,096 encodings of the immediate in unconditional ARM-state `AND r2,r2,#imm`, preserving the encoded rotation. |
| [ARM7TDMI frame](compare/arm.rs) | All save, optional store and reload word positions in 2, 4 and 8 word IRQ-mode frames. The store uses r0 or the incoming LR. Require a proved return at BX or the precise return violation there. |

The [format proofs](lean/Proofs/Immediate.lean) and [ARM cases](lean/Proofs/Arm.lean)
use [MIPS32 Vol. II-A, ANDI](https://pages.hmc.edu/jspjut/class/f2013/e155/docs/MIPS32InstructionSet.pdf#page=53),
[SH-1/SH-2 Appendix A](https://antime.kapsi.fi/sega/files/h12p0.pdf),
[SH-4 §7](https://www.renesas.com/en/document/mas/sh-4#page=143) and
[ARM DDI 0100I A4 and A5.1.3](https://wydawnictwo.btc.pl/wp-content/uploads/2024/11/arm_architecture_reference_manual.pdf#page=446).
The [frame model](lean/Proofs/Frame.lean) retains shared provenance at
equal depth and invalidates any save overlapped by a store. These are
local rules. They assume a common register domain and valid private slots.
See [analysis comparisons](analysis.md) for assignment products, complete
memory policies, liveness, save histories, calls and installed images.

## Branches and PC-relative references

See [address models and verification domains](addresses.md) for the signed
field proofs, checked and wrapping arithmetic, instruction serialization,
delay slots, literal references and the CPU-specific Kani checks.

## Kani input domains

The [memory harnesses](kani/lib.rs) call `program-analysis` with CPU features
disabled. Their bounds are part of the claim.

| Harness | Symbolic input and reference |
| --- | --- |
| `contiguous_span`, `indexed_extent` | All u32 parameters. Compare inclusive Rust endpoints with a u64 exclusive end, including zero widths, inverted indices and overflow. |
| `aligned_word_series` | Any u32 base and stride, indices 1 through 3, word width and alignment. Check each start for the first failure. |
| `first_overlap` | Any u32 base, interval start and length, element widths 1 through 256, indices 2 through 4, stride 8. Restrict to mathematically valid spans. |
| `protection_order` | Arbitrary nonempty 32-bit intervals for the operand, one read grant, two write grants and two protected regions. Check both directions. |
| `strided_policy` | Two arbitrary protected intervals. Compare writes at 4, 8 and 12 of width 2 against a grant of bytes 4 through 9 with the per-transfer checker. |
