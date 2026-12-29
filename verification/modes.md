# Checking modes and operand combinations

[Verification](README.md) · [Manual sources](identity.md#source-coverage) · [Variable lengths](operands.md) · [Static effects](effects.md)

The [pair check](pair.rs) takes a byte string, an instruction built from
the manual fields and a PC. It requires the typed form to be available,
checks the exact encoded bytes and compares the decoded operands and
consumed span. It never constructs either input from the other output.
Separate checks exercise reserved words, out-of-range typed fields and
noncanonical spellings.

## Running the products

Run these from the repository root with the [Rust toolchain](README.md#run-the-checks).

```sh
verification/check.sh identity
verification/check.sh modes
verification/check.sh sweep
```

- `identity` checks instruction names, operand roles and selector tables.
- `modes` runs the [routine products](modes/main.rs) in release mode,
  including several entire coprocessor spaces, placement boundaries and
  [impossible typed forms](modes/forms.rs). Both commands run in `compare`.
- `sweep` runs the [long products](sweep/main.rs) separately. It uses two
  test threads unless `RUST_TEST_THREADS` is set. Budget tens of minutes
  or more. Neither `compare` nor `all` includes this step.

The verification workspace retains overflow checks and debug assertions
in release mode. To replay one long test, keep `--ignored`.

```sh
cargo test --locked --release --manifest-path verification/Cargo.toml \
  --features analysis --test sweep -- vr4300_except_cop1_sweep --exact --ignored
```

## Word coverage

The union of `modes` and `sweep` presents all 2³² words to **each** of
the nine profiles below. The total of 38,654,705,664 profile/word pairs
counts repeated inputs once per profile. This is a partition by wire
bits. Different families use different fixed PCs. A word rejected by a
declared profile may be an alias, reserved or outside the supported ISA.
Rejection alone says nothing about a chip's response.

| Profiles | Partition and independent checks |
| --- | --- |
| [ARM7TDMI and ARM946E-S in ARM state](arm_words.rs) | All 16 conditions × 8 groups × 2²⁵ low bits at `0x04000004`. Interpret the unconditional extension column separately. [Additional transfers](modes/arm32/transfer.rs) vary placement. |
| [Gekko and 750CL](powerpc.rs) | [Primary fields](powerpc/primary.rs), [extended forms](powerpc/extended.rs), floating forms and quantized offsets. Branches use a nonzero CIA near wrap. [Special registers](powerpc/spr.rs) distinguish the two profiles. |
| [PSX R3000A](mips/psx.rs) | All 64 primary opcodes. [GTE](mips/gte.rs) retains ignored bits. [Port tests](../crates/psx-r3000a/tests/source_semantics.rs) vary command modifiers separately. |
| [VR4300 FR=0 and FR=1](mips/vr4300.rs) | 63 primary opcodes plus [COP1](modes/vr.rs). With FR=0, word transfers can select odd FGRs. Single- and double-precision arithmetic both require even FPRs. See the [transfer and arithmetic examples](../reference/profiles/mips.md#vr4300). |
| [Allegrex](mips/allegrex.rs) | CPU, [VFPU](mips/vfpu.rs) and [COP1](modes/cop1.rs) partitions, [slot operands](modes/psp_slots.rs), [VFPU conditions](modes/vfpu_conditions.rs) and [repeat operands](effects.md#allegrex-vfpu). The wire checks include fields outside canonical assembly syntax. |
| [R5900](mips/ee.rs) | 62 primary opcodes plus [COP1](modes/cop1.rs) and [VU0 macros](modes/vu.rs). Control-register direction and interlock are separate inputs. |

The [MIPS driver](mips.rs) puts jumps at a region boundary. Its PC,
sign-extended for VR4300, is `0x8ffffffc`. The separate COP1 products use
`0x80000000` for VR4300 and `0x04000000` for Allegrex and R5900.

The VR4300 profiles admit different word counts for three primary opcodes.
For each of `LDC1` and `SDC1`, FR=1 adds 16 choices of `ft` × 32 bases × 65,536
offsets. For COP1, the additional 281,088 words come from two doubleword
transfers (2 × 32 × 16), eight three-register forms (8 × (32³ − 16³))
and 66 two-register forms (66 × (32² − 16²)). Word transfers, FPU
control transfers and branches contribute no difference.

[MIPS slot pairs](modes/mips_slots.rs) compare assembly placement with
execution under an unrestricted caller policy. They include every R3000A
jump or branch family, both VR4300 FR settings, Allegrex CPU, FPU and
VFPU branches, and the R5900 restrictions specific to likely branches.

## Other fixed lengths

- [SH-2](identity/superh.rs) and [SH-4](identity/superh/sh4_words.rs)
  classify all 65,536 words per profile. The latter checks all four
  PR/SZ combinations. [F-group effects](modes/sh4_banks.rs) cross the
  general and floating banks, including unknown bank selections.
  [Slot checks](modes/superh_slots.rs) classify each word again under a
  delayed branch and cross the four SH-2 direct delayed branch fields
  with the three PC-relative operands at two boundary PCs. See the
  [proofs and effect rows](effects.md#sh-2-and-sh-4).
- [Thumb](identity/arm.rs) uses both halfword placements on both CPUs.
  [Long branches](modes/arm.rs) check all 2,048² high and low field pairs
  for BL and BLX, the forbidden low bit and incomplete sequences.
- [V810](identity/v810.rs) splits short encodings from the 24 long primary
  groups. [Long words](v810_words.rs) cross each of their 1,024 first
  halfwords with every second halfword. [System register access](../crates/v810/tests/system_operands.rs)
  and [cache image alignment](modes/v810.rs) have separate effect tests.

## Limits of the products

Neither a complete word partition nor an encode/decode round trip covers
every typed input, initial state or run of several instructions. The
[profile rules](../PROFILE_SEMANTICS.md#profile-matrix) define the
static boundary. `form` checks placement-independent restrictions.
`encode_one` also checks the supplied placement. Static effects may
require additional state even after both checks pass.

[ARM banks](modes/arm32/banks.rs), [EE byte views](modes/ee_bytes.rs),
[VU masks](modes/vu_effects.rs), [PSP prefixes](modes/psp_prefix.rs)
and [paired singles](modes/powerpc_lanes.rs) use separate finite domains.
For example, varying all 20 bits of one PSP source prefix leaves the
simultaneous variation of both prefixes to the narrower [VCMP harness](../crates/allegrex/src/semantics/effects.rs).
The checks do not execute floating-point arithmetic or model device state.

## ARM register lists

The [ARM register-list sweep](sweep/arm_blocks.rs) exercises the
[word APIs](../reference/analysis/arm-words.md). Select the `analysis`
feature to include it. It checks NE in IRQ with SP and FIQ with R8 on
ARM7TDMI and ARM946E-S. At each point, cross all 32 P/U/S/W/L selections
with all 65,536 masks. Of 8,388,608 profile inputs, 2,882,624 must be
rejected under the profiles' defined-value rules. The remaining 5,505,984
yield 43,520,576 individual register words. The reference steps directly
from the base, visiting registers in reverse for decrementing modes.
Count the words independently from the number of free and required bits.

```sh
cargo test --locked --release --manifest-path verification/Cargo.toml \
  --features analysis --test sweep -- arm_blocks::every_arm_register_list --exact --ignored
```
