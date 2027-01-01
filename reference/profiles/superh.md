# SuperH profiles

[Profile matrix](../../PROFILE_SEMANTICS.md#profile-matrix) · [Rust types](../../guides/setup.md#choose-a-profile-type) · [Static semantics](../../SEMANTICS.md)

## SH-2

Crate source for [`sh2`](../../crates/sh2/src/lib.rs)

**Profile boundary and state.** `Sh2` covers the fixed-width SH-2 profile and
excludes SH-DSP and later SuperH forms. A code location is an aligned 32-bit
address.

**Locations and flow.** Locations cover R0-R15, SR fields, GBR, VBR, MACH, MACL, PR,
and symbolic memory. Pre-decrement, post-increment, MAC address updates, implicit R0
operands, and trap or exception stack updates are first-class accesses. Flow covers
conditional branches with and without delayed execution, BRA/BSR, BRAF/BSRF,
JMP/JSR, dedicated RTS and RTE forms, the TRAPA synchronous boundary, SLEEP as a
wait, and the architecture's illegal delay-slot rules.

[TRAPA, §6.67](https://www.bitsavers.org/components/hitachi/superH/1995_SH1_SH2_Programming_Manual_3rd_Edition.pdf#page=154)
writes PC and SR to the eight-byte R15 frame and reads a longword handler
pointer at `VBR + 4 * imm`. The vector read is a memory access. The pointer
value remains an indirect control target.

[RTE](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=245)
reads PC and SR from the incoming R15 and R15 + 4. For the **same**
incoming R15 its `ExceptionReturnFrame` is disjoint from the
[`ExceptionFrame` written by TRAPA](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=278)
at R15 − 8. Across instructions use `MemoryLocation::exception_frame_start`
with each entry R15. [Returning from the trap](../../crates/sh2/tests/exception_frame_alias.rs)
with R15 already decremented by eight reads the saved frame. This
address calculation does not authorize exception handling in the
ordinary [memory policy](../analysis/memory.md#superh-address-updates).

**References and classification.** PC-relative loads and MOVA produce static
references under the architecture's alignment rules. Direct branches and linked
transfers produce code targets. Every 16-bit word has an exact assigned-or-reserved
classification, while placement errors remain errors.

**PC-relative slots.** [MOV.W and MOV.L](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=218)
and [MOVA](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=229)
use the address after the slot's transfer plus two. For an ordinary
instruction use `literal_pool_address(location)`. For a known successor use
`delay_slot_literal_address(destination)`. Apply longword alignment **after**
adding two. At 0x1000, `BRA 0x1020` with `MOV.W @(1,PC),R0` in its
slot reads 0x1024. Executing the same load normally at 0x1002 reads 0x1008.

[Slot propagation](../analysis/flow.md) updates both the memory operand and
the static reference. It returns `UnresolvedSlotAddress` for an indirect
destination or when BT/S or BF/S can produce two different effective
addresses. The [register analysis](../../crates/program-analysis/src/profiles.rs)
still excludes PC-relative slots because its literal pool lookup operates
on ordinary instruction locations. Both SuperH profiles reject the
[forbidden slot forms](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=144)
during slot propagation.

**Semantic gate.** The manual instruction list supplies the form denominator and
independent access facts. The gate includes every implicit register update and
delay-slot restriction; an exhaustive match over the production instruction enum is
only an implementation check.

## SH-4

Crate source for [`sh4`](../../crates/sh4/src/lib.rs)

**Reserved state and slots.** The
[SH-4 Software Manual, FPSCR](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=37)
reserves PR=SZ=1. This explicit input still identifies non-F-group
instructions, including a load that restores FPSCR. An F-group word in
that state retains its raw word only in the rejected classification.
Neither a typed operation from another profile nor a correctly aligned
address establishes defined FPU behavior. The
[slot illegal instruction list](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=130)
also prohibits both register and post-increment loads of SR in any delay
slot. SH-4 prohibits even the PC-relative MOV and MOVA forms allowed
on SH-2. The unconditional slot check does not prove execution privilege.

**Profile boundary and state.** The four `Sh4Pr*Sz*` profiles make FPSCR.PR and
FPSCR.SZ part of instruction identity. SR.MD/RB and FPSCR.FR are required semantic
context because they select physical general and floating-register banks without
changing instruction extent. A code location is an aligned 32-bit address. FSCHG and
FRCHG produce known state transitions; a general SR, RTE, or FPSCR write makes the
successor profile or bank context unavailable unless the written state is
independently established. An uncomposed delay slot preserves the known context at
its entry but leaves post-slot FPSCR and floating-bank context unknown because
permitted slot instructions can change them. An RTE slot starts with unknown
general-register bank context because its instruction executes using the SR restored
from SSR.

**Locations and flow.** Locations cover physical general and banked registers, SR
fields, GBR, VBR, SSR, SPC, SGR, DBR, MACH, MACL, PR, FPSCR fields, FPUL, scalar,
double, extended, pair, and vector floating registers, plus symbolic memory.
Physical R0-R7 bank selection and FR/XF overlap are resolved from explicit context
or conservatively unioned when the context is unknown. Flow uses the same SuperH
transfer and delay-slot concepts as SH-2 while retaining SH-4-specific trap,
exception-return, wait, and state locations.

The [F-group and bank comparisons](../../verification/modes/sh4_banks.rs)
check each PR/SZ profile with both known banks and the unknown bank for
each register file. [FABS](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=275)
and [FNEG](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=315)
change the sign in the even FR of a double. The adjacent FR is untouched.
Arithmetic clears Cause. Most exception sources update [sticky Flag bits](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=149)
conditionally. [FIPR and FTRV](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=151)
always set I. Both read the previous Flag field and write the merged
field even for an exactly representable inner product. Integer-to-double
[FLOAT](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=298)
is exact and leaves Flag alone. These normal-path storage facts do not
decide the actual exception sources or their handling.

[FPSCR inputs](../../crates/sh4/tests/fpscr_inputs.rs) distinguish
`RoundingMode` (RM) and `DenormalMode` (DN) from those status updates.

| Inputs | Instructions |
| --- | --- |
| RM and DN | FADD, FSUB, FMUL, FDIV, FSQRT, FMAC, FIPR, FTRV, FCNVDS |
| DN | FCMP/EQ, FCMP/GT and FCNVSD |
| RM | Single-precision FLOAT |
| Neither | Double-precision FLOAT, [FTRC](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=325), raw moves and sign changes |

[TRAPA, §9.100](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=424)
saves the unbanked R15 in SGR, saves SR and the return PC in SSR and SPC,
and writes TRA and EXPEVT. The immediate in `IndirectTarget::TrapVector`
identifies the trap. All immediates dispatch to `VBR + 0x100` without a
vector-table data read.

**Register and memory identity.** The [SH-4 Software Manual](https://www.renesas.com/en/document/mas/sh-4-software-manual)
sections 2 and 7 distinguish architectural registers from memory operands.
For example, a pre-decrement save writes the base register and memory.
The memory write cannot name PR or an FR lane. Possible overlap between
symbolic memory addresses, cache lines and addressable MMU state remains
conservative. Device behavior and physical aliases require separate evidence.

**Cache and store queue operations.** [OCBI, OCBP and OCBWB](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=377)
can miss. Only OCBP and OCBWB can write a dirty hit to external memory.
[PREF](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=382)
has three possible 32-byte external effects. The access list is a union
of paths. A cache hit can avoid all three.

| Addressing form | Conditional effect |
| --- | --- |
| `CacheBlock(r)` | Read the requested block on a fill or write it on a dirty purge or write-back. `MemoryLocation::cache_block_start(rn)` returns its aligned effective address outside P2 and P4. |
| `EvictedCacheBlock(r)` | Write a [displaced dirty line](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=88). Its old tag cannot be recovered from Rn. |
| `StoreQueueDestination(r)` | Write the selected [store queue](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=101). Rn bit 5 selects both the queue and QACR when translation is off. |

[TAS.B](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=422)
purges the requested line before the locked byte read and write. A dirty
hit adds a conditional 32-byte write to `CacheBlock(r)`. A clean hit
invalidates the line without that write.
[MOVCA.L](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=368)
always stores one longword. A copy-back miss allocates without a fill
and may write a displaced dirty line to `EvictedCacheBlock(r)`, following
[§4.3.3, case 3e](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=89).
A write-through miss leaves the line intact. Both instructions report
conditional cache-line reads and writes. The scalar accesses remain
unconditional. See the [cache return proof and cases](../../verification/implicit.md#sh-4-cache-returns).
The list describes possible effects, without a bus order.

The [address tests](../../crates/sh4/tests/cache_effects.rs) use
`store_queue_destination(0xe000_005c, 0, [12, 16])` to get
`Some(0x0c00_0040)`. With MMUCR.AT set the method returns `None`.
Neither calculation establishes permission or that a transfer occurred.
The [memory policy](../analysis/memory.md#superh-address-updates)
keeps these operations unsupported. Ordinary loads and stores are
described by their operands without simulating the cache.

**References and classification.** PC-relative literal loads and MOVA produce static
references with the SH-4 alignment rules. Every 16-bit word is classified under one
explicit FPSCR profile; the same word may legitimately classify differently under
another profile, and no implicit default is permitted.

**Semantic gate.** The SH-4 manual opcode space is evaluated independently for every
FPSCR profile. Semantic coverage separately proves FPU register grouping,
banked-register effects, FPSCR writes, delay slots, and implicit system-register
accesses.
