# Symbolic checks of Rust analysis functions

After [Kani setup](README.md#run-the-checks), run
`verification/check.sh kani analysis`, `verification/check.sh kani profiles`
and `verification/check.sh kani tables`. All three groups use the parent
workspace's `program-analysis` crate. The harnesses are compiled only
under `cfg(kani)`. Bounds on loops are checked by unwinding assertions.

The [Lean comparisons](analysis.md) exercise complete public operations.
These harnesses check smaller Rust functions with symbolic arguments.
For example, the assignment worklist and the frame map use allocation.
Kani covers the decisions that change their contents. The public API
comparisons exercise the collections and graph traversal.

## Profiles

The [17 operand harnesses](operand-profiles.md#symbolic-domains) and
15 [branch checks](branch-conditions.md) share this group with the
[11 wide MIPS call checks](wide-calls.md#symbolic-rust-checks). The group enables only
`i386`, `powerpc-gekko-750cl`, `r5900`, `tlcs900h`, `v810` and `vr4300`.

## Analysis

The [ten segment and page harnesses](banked-memory.md) use `v30mz` and
`huc6280` in addition to the default profiles. They check address arithmetic,
register widths, page selection and a two-predecessor fetch.
Five more cover [HuC6280 block and certificate rules](page-transfers.md).
Seven cover [V30 string addresses, outcomes, branches and row inclusion](segmented-strings.md#symbolic-rust-checks).
Three cover [NEC Jcc, counters and byte arithmetic](branch-conditions.md#v30-and-v30mz).

[Entry masks](../crates/program-analysis/src/guarded/proofs.rs) cover
all five [assignment domains](guarded-coverage.md#entry-assignments).
For any retained subset of the five bits, compare a candidate with
the individual field requirements. A second check covers arbitrary
32-bit sets and each of the 16 positions of the compatibility query.
In a temporary build, ignoring parity in the retained bits and
discarding the upper half of the set each produced a counterexample.
Both checks succeeded again with those changes removed.

See [guarded paths](guarded-paths.md) for SH slot selection and ARM carry-dependent addresses.
See [Thumb branches and ARM arithmetic](arm-results.md#symbolic-rust-checks) for four harnesses and the restricted long multiplier domain.
See [MIPS guards](mips-guards.md#symbolic-rust-checks) for predicates, slots, links and delayed destinations.
See [guarded repeats](guarded-repeats.md#symbolic-rust-checks) for exit flags and certificate widths.
See [nested frames](nested-frames.md) for call-site alignment and stack limits.
See [concrete stack storage](stack-storage.md) for byte reservations and SP after return.
See [repeat graphs](repeat-graphs.md) for search lengths, widening and exit projections.
See [mapped transfers](mapped-transfers.md) for storage projection and interfering saves.

| Harness | Inputs and property |
| --- | --- |
| [ccr, cmpi, cp](../crates/program-analysis/src/proofs/conditions.rs) | All 16 MC68000 conditions on independent set, clear or missing N/Z/C/V bits. CMPI.B/W/L on D0 with arbitrary register and immediate bits, checked against widened differences. Z80 immediate CP plus a JP condition with any byte operands and any retained flag subset. Compare decisions with the set of compatible concrete flag states. |
| [ARM guards](arm-guard.md#symbolic-rust-checks) | Predicate decisions for every NZCV subset, arbitrary CMP operands, arithmetic flags, immediate TST, [shifts and carry inputs](arm-carry.md#symbolic-checks), and predicated clobbers. |
| [huc6280_compare, rp_compare, wdc_modes](../crates/program-analysis/src/proofs/conditions/compare_flags.rs) | Immediate CMP/CPX/CPY with all byte or word operands on HuC6280, RP2A03, W65C816 emulation and all four native modes. Compare any status branch and any retained subset of N/Z/C/V against all compatible flag states. Derive N/Z/C from widened subtraction and allow either incoming V. |
| [sh2_compare, sh4_compare](../crates/program-analysis/src/proofs/conditions/compare_flags.rs) | Arbitrary R0 and R1 words, immediate byte and branch displacement. Compare T from the [integer producers](compare-flags.md) against signed order via bias, matching byte masks, immediate extension or bit tests. Check all four selectors with known or missing T. SH-4 uses PR=SZ=0 and either known general bank. |
| [budget, binding](../crates/program-analysis/src/choices/proofs.rs) | All valid frontier sizes through 256, zero through 257 children, two distinct source indices with arbitrary pairs of u32 values. Only the first unbound source requests a split. Repeated reads use the binding. |
| [word, doubleword, block_endpoints](../crates/program-analysis/src/memory/arm/proofs.rs) | All u32 bases, signed choice of 12-bit pre/post-indexed word displacement, present or absent IRQ SP, and 8-bit offset doubleword displacement in either direction. Check overflow, storage and rotation. For blocks, use 1–16 words in every addressing mode. |
| [selected_offsets, checked_update, irq_save](../crates/program-analysis/src/memory/arm/words/proofs.rs) | All 16-bit register masks. Compare byte offsets with architectural rank. Check write-back for every valid block extent. For a conditional IRQ store with a supplied eight-byte effect, vary SP and its availability. The [list sweep](modes.md#arm-register-lists) separately checks decoding through word projection. |
| [sh4_predecrement, sh2_mac, sh4_mac](../crates/program-analysis/src/proofs/operands.rs) | All u32 inputs for the SH-4 R15 longword store and both SH-2 and SH-4 shared-register MAC.W/L on all GPRs. Start with typed entry-relative locations and check both MAC operand ranges. |
| [psx_merge, allegrex_merge](../crates/program-analysis/src/proofs/lanes.rs) | Both sides of a merge, all u32 base values and i16 displacements. For the 16-byte Allegrex group use word lanes and multiples of four as offsets. |
| [stack_step, multiple](../crates/program-analysis/src/proofs/lanes.rs) | MC68000 supervisor A7 predecrement by two for one byte. MOVEM word and longword counts from all 16-bit masks. MOVEP word and longword groups with all i16 displacements. Check the full extent against the 24-bit bus edge and any u8 element index. |
| [register_order, address_register_transfer, data_register_transfer](../crates/program-analysis/src/memory/m68000/movem/proofs.rs) | MC68000 MOVEM. For all 16-bit masks and positions, compare the slot from the low address with the number of earlier transfers. Vary the base, its position, A7 bank, size and write-back. Check D0–D7 with unknown, word-only or complete inputs. The [public comparison](effects.md) covers decoding and list assembly. |
| [sm83_indirect](../crates/program-analysis/src/proofs/lanes.rs), [stack_word](../crates/program-analysis/src/memory/z80.rs) | SM83 BC and high-page C, each component known or absent. Z80 PUSH/POP BC for every incoming SP, including a split at zero. |
| [page_addresses](../crates/program-analysis/src/memory/rp2a03.rs), [split_bytes](../crates/program-analysis/src/memory/w65c816.rs) | RP2A03 zero-page X and page-one stack offsets 0–2, all byte inputs. W65C816 starts in the 24-bit space, widths 1–4 and wrap periods of 8, 16 and 24 address bits. |
| [forwarding, after_slot](../crates/program-analysis/src/proofs/flow.rs) | PS1 LWL/LWR selectors, both orders and all GPR indices, including zero and base aliases. A plain LW cannot forward. SH-4 keeps the destination PC and takes the banks and FPSCR from the slot, including unavailable fields. |
| [slot, retention](../crates/program-analysis/src/frames/state/proofs.rs) | All u32 depths, offsets and lengths. For valid descending save and write intervals, exhibit a byte lost on every rejection and check an arbitrary witness on retention. |
| [return_state, link_overwrite](../crates/program-analysis/src/frames/arm/proofs.rs) | ARM/Thumb expected, current and exchange states, unknown expected state and all entry-register origins or no origin. Model a call with r4 and LR, with or without an r4 guarantee. |
| [overlap, split](../crates/program-analysis/src/memory/image/storage/windows/proofs.rs) | Arbitrary valid u32 translated intervals and logical origins. Check the least overlap against any common byte. Project a four-byte write across two adjacent windows or a one-byte gap with arbitrary fitting base and first offset. |

See [repeat operations](repeats.md) for six additional checks of Z80,
W65C816 and HuC6280 counters, permissions, byte sets and prior writes.

## Tables

[Record checks](../crates/program-analysis/src/bounds/proofs.rs) compare
four-byte table construction and the required image length with 64-bit
arithmetic for arbitrary u32 bases and counts. A second check reads two
records from opposite ends of a slice of zero through nine bytes. It
compares addresses and all eight data bytes with their original positions.

[Two harnesses](../crates/program-analysis/src/bounds/strided/proofs.rs)
check `first_shared_byte` against all nine element pairs of two layouts.
The left indices are 1–3, width two and stride four or eight. The right
indices are 2–4, width one and stride four. Both origins range over all
u32 values that fit the last byte. Layouts are constructed directly
with known dimensions. The [constructor checks](README.md#kani-input-domains)
cover extent and alignment separately.

The mixed-stride case exercises the floor sum and can take substantially
longer than the other checks. It has its own CI group with the same-stride
case. See the [general intersection proof](lean/Proofs/Shared.lean) and
[whole-period shortcut](lean/Proofs/Search.lean) for the mathematical model.

## Snapshot positions

[The byte checker](../crates/program-analysis/src/memory/image/output/proofs.rs)
uses two symbolic file cells, arbitrary prior claims, 64-bit addresses
and any optional file position. Acceptance requires an unoccupied cell
at that position holding the exact byte. The harness also checks which
cell is claimed and that a collision retains both full addresses. The
[Lean model](contracts.md#installed-functions) checks composition over
arbitrary finite lists of bytes.

For linear snapshots, `linear_positions` checks a symbolic base,
two addresses and a candidate file position against widened addition.
It also checks that two mapped bytes sharing an offset must have the
same address. The [linear output proof](lean/Proofs/LinearOutput.lean)
assumes the disjoint logical inventory established at preparation.
