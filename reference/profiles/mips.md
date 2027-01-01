# MIPS profiles

[Profile matrix](../../PROFILE_SEMANTICS.md#profile-matrix) · [Rust types](../../guides/setup.md#choose-a-profile-type) · [Static semantics](../../SEMANTICS.md)

## Register jumps with a discarded link

PSX R3000A, both VR4300 FR profiles, Allegrex and R5900 encode the
destination register of JALR independently of its source. JR and JALR
through GPR zero have a direct target at address zero. Other sources
produce an indirect target. Both execute the mandatory slot. A writable
JALR destination retains the return site regardless of ABI. A destination
of zero discards the link and has no return edge.

Equal JALR source and destination registers, including two zeroes, remain
encodable. Static semantics reports `SemanticError::AliasedLink` because
the transfer is undefined. See [IDT R30xx, Appendix A, JALR](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf)
and [VR4300, JALR](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=437).

## Branches with a fixed outcome

Equality comparisons of the same GPR and sign tests of GPR zero determine
the outcome without register tracking. `ControlFlow::delayed_branch` keeps
only possible transfers and fallthroughs. A false ordinary branch executes
the mandatory slot and continues at PC + 8. A false likely branch skips
the slot entirely, preserving the incoming Allegrex prefixes. Its encoding
still includes the original branch displacement. Branch-and-link writes
the link even when no transfer or return edge remains.

Allegrex follows the shared MIPS32 operand restrictions. It and R5900
also reject a source of GPR 31 for BLTZAL, BGEZAL and their likely forms
in static semantics. The Allegrex assembler checks both link restrictions.
The R3000A and VR4300 profiles model a single execution of the linking
branches using the old register value. They make no guarantee about
restarting such a branch after an exception in its slot.

See [IDT R30xx, Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf),
[NEC VR4300, BGEZAL](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=388),
[MIPS32 Volume II, BEQL](https://courses.cs.washington.edu/courses/cse378/resources/mips32v2.pdf)
and the [EE Core manual, BEQL and BLTZALL](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf).
For BLTZALL, the operation on p. 42 explicitly nullifies the slot on false.

## Delay-slot placement

A branch is still a branch when its predicate is fixed. Assemblers check
adjacent instruction spans. Allegrex, R5900 and VR4300 allow a fragment
to end at a branch and do not infer instructions from embedded data.
[Slot propagation](../analysis/flow.md) requires an instruction at each
executed slot. A statically annulled slot creates no execution edge. For
example, R5900 assembly rejects MTSA immediately after BNEL r1,r1, while
propagation from that branch skips the MTSA entirely.

The [R3000](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=217)
and [VR4300](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=369)
prohibit a jump or branch in another transfer's slot. VR4300 also prohibits
[ERET](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=434).
[EE Core v6.0 p. 25](https://docs.alexrp.com/mips/ee.pdf#page=25)
excludes all three plus SYNC.L, SYNC.P and CACHE. Its likely branches
also exclude MTSA, MTSAB, MTSAH, TLBR, TLBWI and TLBWR. This check covers
delay slots only. It does not check general CACHE synchronization, dual
issue or pipeline timing. See the [placement tests](../../verification/modes/mips_slots.rs)
and the [Allegrex operand rules](#allegrex).

## Partial loads and stores

Use `MemoryLocation::resolve(base)` to obtain the selected byte range.
GPR zero ignores the supplied value. The three profiles that use
`MemoryWidth` return `None` for invalid block dimensions. The R3000A
keeps its existing direct return type. For struct literals on Allegrex,
R5900 and VR4300, specify `selection` in addition to `address` and
`width`. A merge width names the containing block. A resolved
`Reference::Memory` reports the first transferred byte and actual count.

Left transfers select bytes through the addressed byte on little-endian
PS1, PSP and PS2. The native big-endian VR4300 profiles select bytes
from it to the block end. Right transfers reverse those choices.
The VR4300 profiles assume native data byte order, with reverse-endian
user loads and stores outside their contract (NEC §12.9.2). SC/SCD
references remain conditional even with a constant address.

[PSP SVL.Q and SVR.Q](https://pspdev.github.io/vfpu-docs/#svlq) select
whole 32-bit elements. [EE LQ and SQ](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf)
clear the low four address bits **after** adding the displacement.
[VU LQC2 and SQC2](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/VU_Users_Manual.pdf)
require alignment and retain the original effective address. This model
does not dispatch alignment exceptions.

R5900 store reads name the selected GPR bytes. Merge loads also read
the retained bytes. For LWR the table on p. 83 resolves an inconsistent
byte test on p. 82. Loading the entire low word sign-extends it, while
a partial load preserves bits 63..32. For PSP quadword merges the first
required component is W on the left and X on the right. An unknown base
makes the other components conditional.

## Exception state on VR4300 and R5900

Status.ERL selects EPC or ErrorEPC on ERET. Both reads are conditional.
During exception entry Status.EXL can protect the current EPC even if
the exception is certain. See [NEC §§5.4.7, 6.3.7 and ERET](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf)
and [EE Core User's Manual p. 76](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Users_Manual.pdf).
On VR4300, LL and LLD write CP0 LLAddr and set LLbit. SC and SCD test
LLbit. ERET clears it. Cache invalidations are outside the instruction
effects. PSP has its own [COP0 contract](#allegrex).

Cause is tracked as one register. An exception update or a Compare
acknowledgement preserves other interrupt fields, so both read and
write Cause. The same rule applies to software updates of the PTE base
in Context and VR4300 XContext. On VR4300 a software Cause transfer can
only change the two software interrupt bits.
[EE DI and EI](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf#page=314)
inspect Status even if permission to change EIE is absent.
Their Status write is conditional.

**FPU state.** VR4300 arithmetic updates Cause even for exact results
and preserves sticky flags and enables. MOV does neither.
[Conversions to double](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=573)
from single precision or a 32-bit integer need no rounding-mode input.
The [EE FPU](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Users_Manual.pdf#page=158)
groups current and sticky arithmetic flags in one location, which
requires an input as well as an output when arithmetic replaces the
current flags.

For integer trap instructions, identical registers, comparisons with
unsigned zero and immediate comparisons of the zero register can fix
the result. Unsigned immediate comparisons sign-extend the field first.
Only a possible trap accesses exception state. R5900 also omits the
overflow edge for adding zero, subtracting zero or subtracting a
register from itself. MOVN and MOVZ on PSP and PS2 read the condition
unconditionally. The move source and destination follow its result.

## PlayStation R3000A

Crate source for [`psx-r3000a`](../../crates/psx-r3000a/src/lib.rs)

**Profile boundary and state.** `PsxR3000A` covers the declared MIPS I integer core,
PlayStation COP0 forms, COP2 transfers and memory operations, and documented GTE
commands. It has no implicit decode mode. A direct code location is an aligned
32-bit virtual address. Static semantics validates typed operands and target
reachability at the supplied PC. Invalid fields return `SemanticError::Encode`.
The unplaced `written_gpr` query rejects invalid fields with `None` and
defers displacement and jump-region checks until placement.

**PS1 COP0 transfers.** `MFC0` and `MTC0` with rd 0, 1, 2, 4 or 10
raise a [Reserved Instruction exception](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#cop0r0r2-cop0r4-cop0r10-cop0r32r63-na).
The decoder reports `ReservedEncoding` and the encoder reports
`ReservedCop0Register`. [Numbers 16–31](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#cop0r16-r31-na)
remain encodable. They have no COP0 storage and a read leaves the GPR
unchanged. Writes to TAR, BadA, EPC and PRID have no COP0 destination.
[CAUSE](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#cop0r13-cause-read-only-except-bit8-9-are-rw)
is tracked as a whole register. MTC0 replaces only Sw at bits 8–9,
preserving ExcCode. SYSCALL and BREAK replace ExcCode while retaining
Sw. All three [read and write CAUSE](../../crates/psx-r3000a/tests/cop0_transfers.rs).

**Delay-slot traps.** [TAR](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#cop0r6-tar-target-address-r)
receives the destination when a taken branch's slot traps. A standalone
PC does not identify the previous branch or its outcome, so SYSCALL and
BREAK report a [conditional write](../../crates/psx-r3000a/tests/cop0_target.rs)
to `Cop0Register::TAR`. Ordinary branches do not write TAR. This scope
excludes asynchronous interrupts and incidental faults.

**Locations and flow.** Locations cover each GPR, HI, LO, implemented COP0 registers
and status fields, GTE data and control registers, and symbolic memory. Register
zero never reports an architectural write. Loads, unaligned merge operations, link
instructions, multiply/divide results, and every GTE command include their implicit
accesses. Flow distinguishes branches, jumps, link-producing transfers, SYSCALL and
BREAK traps, and their mandatory delay slots. `JR $ra` remains an indirect jump; an
ABI convention does not turn it into a dedicated return instruction.

**HI and LO.** MTHI and MTLO write their target and may invalidate the
other word. A move can cancel an unfinished product. The static point
does not tell whether that happened. See [IDT R30xx, MTHI and MTLO](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=261)
and [PSX-SPX, Multiply/divide](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#multiplydivide).
The profile does not infer a cycle count or an interrupt restart rule.

**References and classification.** Placed branch and jump targets are code targets.
Base-plus-offset memory operands remain symbolic ISA accesses; a separate
value-analysis layer may refine them. Every 32-bit word receives an exact profile
classification; reserved fields and out-of-profile selectors preserve the four
source bytes only in the non-executable classification result.

**Unaligned transfers.** [IDT SWL/SWR](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=284)
and the [PSX-SPX byte tables](https://psx-spx.consoledev.net/cpuspecifications/#unaligned-loadstore-details)
select bytes within one little-endian word. LWL/SWL include the word start
through the effective byte. LWR/SWR include that byte through the word end.
`MemoryLocation::merge` now carries `Option<MergeSide>`. Use `.is_some()`
for the old Boolean test. `byte_len` remains the operand width.
`resolve(base_value)` returns the actual transferred interval. Zero-based
references use this interval. Relative overlap uses all four possible base
residues and returns unknown on disagreement. A partial load depends on
the prior destination. Stores have no architectural read of adjacent
bytes. This model does not predict bus cycles or device effects.

**GTE registers.** [PSX-SPX GTE](https://psx-spx.consoledev.net/geometrytransformationenginegte/)
describes SXYP, the IRGB/ORGB color conversion, and LZCS/LZCR. COP2
transfers report backing registers. The encoded port remains in the
instruction. SXYP reads SXY2 and pushes the FIFO on write. Both color
ports read IR1 through IR3. Only IRGB writes them. LZCS updates LZCR.
Writes to ORGB and LZCR leave the data registers unchanged. NCS/NCT
copy RGBC.CODE. MVMVA matrix 3 depends on RGBC, IR0, RT13 and RT22.
These are dependencies, with no coprocessor timing or flag-value proof.

**Semantic gate.** Independent entries cover the MIPS core, COP0, COP2 transfer, and
every documented GTE command.
[BLTZAL and BGEZAL](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/)
compare the incoming source and write PC + 8 to `$ra` on both paths, as in
[IDT R30xx table 2.6b](https://stuff.mit.edu/afs/sipb/contrib/doc/specs/ic/cpu/mips/r3051.pdf#page=34).
The gate includes these unconditional writes, delay-slot behavior, merge-load
read-modify-write effects, and GTE accumulator and flag effects rather than
inferring them from operand names.

## VR4300

Crate source for [`vr4300`](../../crates/vr4300/src/lib.rs)

**Profile boundary and state.** `Vr4300Fr0` and `Vr4300Fr1` cover the declared MIPS
III CPU and the FPU combinations valid under the selected CP0 Status.FR state while
excluding an opaque CP2 operation field. FR is decode-profile state because it
changes FPU register validity and physical pairing. A direct code location is an
aligned 64-bit virtual address. A general Status write makes the successor profile
unavailable unless FR is independently established; ERET preserves the selected FR
profile while restoring its architectural control state.

[NEC p. 557](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=557)
distinguishes the general registers of the FPU (FGRs) used for data transfers
from the logical floating-point registers (FPRs) used for computation.
With FR=0, `MFC1`, `MTC1`, `LWC1` and `SWC1` can select either 32-bit half
of a pair. Doubleword transfers must select the even FGR in the pair.
All computational instructions, including single-precision arithmetic,
require even FPRs.

A write covers every byte whose old value is lost. A word from
[`LWC1`](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=593)
or [`MTC1`](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=596)
replaces one 4-byte FGR in FR=0 and one 8-byte FGR in FR=1, leaving its
upper half undefined in FR=1. A word read from an FGR and the memory side
of a word transfer still cover four bytes. Computational `StoreFPR` writes
eight bytes in both modes. A single or word result leaves the other half
undefined, including the odd partner in FR=0
([NEC pp. 557–558](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=557)).

For example, the [profile test](../../crates/vr4300/tests/profile_census.rs) accepts
`0x44010800` ([MFC1](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=594)
from FGR 1) with FR=0. It accepts `0x46041040`
([ADD.S](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=560)
with destination FPR 1) only with FR=1.

[`C.cond.fmt` (NEC p. 565)](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=565)
compares `fs` (bits 15–11) with `ft` (20–16). Bits 10–6 must be zero.
FR=0 requires both inputs to be even. FR=1 also allows odd inputs.

Both codecs preserve `DMFC0` and `DMTC0`. Static semantics and checked
assembly return `SemanticError::UndefinedCp0Doubleword` for a 32-bit
CP0 target. EntryLo0/1, Context, BadVAddr, EntryHi, EPC, XContext and
ErrorEPC have 64-bit layouts. This checks the register format only.
Privilege and CPU operating mode remain caller obligations. See
[NEC pp. 419–420](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=419)
and [the transfer matrix](../../crates/vr4300/tests/cp0_transfers.rs).

CP0 moves have no software write to Random, BadVAddr, PRId or CacheErr.
Writing Wired resets Random. Writing Compare acknowledges the timer
interrupt in Cause. The access is reported at register granularity.
See NEC §§5.4 and 6.3.

**Locations and flow.** Locations cover GPRs, HI, LO, LLbit, CP0 registers and
fields, the physical FGR storage and FR-selected FPR views, FPU control, typed CP2
transfer registers, and symbolic memory. Register zero never reports a write. Loads,
stores, atomic operations, TLB/system forms, floating operations, and coprocessor
transfers include implicit locations. Flow covers normal and likely branches,
coprocessor branches, jumps, link-producing transfers, synchronous traps including
SYSCALL/BREAK, ERET as a dedicated exception return, and delay-slot execution or
annulment. A jump through the conventional link register remains an indirect jump.

**References and classification.** Placed branches and jumps form code targets.
Memory operands remain symbolic without register values. Every 32-bit word has an
exact classification under the selected FR profile, and the rejected result cannot
make an FR-invalid FPU form or excluded CP2 operation bits executable.

**Semantic gate.** CPU, COP0, and FPU tables remain independently sourced and are
evaluated under both FR profiles. The semantic denominator includes FGR pairing,
odd-register validity, branch-likely slots, 64-bit register effects, LL/SC state,
FPU condition fields, and the explicit CP2 exclusion.

## Allegrex

Crate source for [`allegrex`](../../crates/allegrex/src/lib.rs)

**Profile boundary and state.** `Allegrex` covers the declared PSP CPU, FPU, and
VFPU manuals. A direct code location is an aligned 32-bit address. The current VFPU
source, target, and destination prefixes are semantic context because they select
source components and destination masks without changing instruction identity.

**Delay slots.** The [ALLEGREX manual](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf#page=45)
(pp. 13–18, 22–23, 31–32, 44–46) restricts [slot placement](#delay-slot-placement). A JAL or
linking sign branch protects R31. JALR protects both rs and rd, including
rs when rd is zero. A possible write counts. A discarded write to zero
and an impossible conditional move do not. BC1F/T and their likely forms
prohibit CTC1. The [assembler](../../crates/allegrex/src/assembler.rs)
and reached-slot analysis enforce these rules even with an unrestricted
caller policy. See [paired cases](../../verification/modes/psp_slots.rs)
and [Kani register checks](../../crates/allegrex/src/semantics/effects.rs).

**SEB.** [Page 108](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf#page=108)
prints the low function bit set. The profile uses the SPECIAL3 and BSHFL
tables on [p. 135](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf#page=135),
function 32 and sa 16. The [selector tests](../../crates/allegrex/tests/manual_cpu_fpu_coverage.rs)
also reject the other low bit for all 1,024 register pairs.

**PSP COP0 status transfers.** The codecs preserve all five selector
bits of `MFC0` and `MTC0`. [YAPSPD §4.3.1](https://uofw.github.io/upspd/docs/hardware/psp_doc.pdf#page=38)
lists BadVAddr, PRId, SCCode and CPUId as read-only. Static analysis
reports no software write by MTC0. [SYSCALL](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf#page=92)
records its code in [SCCode](https://uofw.github.io/upspd/docs/hardware/psp_doc.pdf#page=117). BREAK does not. For absent TLB registers and
selectors of unspecified access, `Allegrex::semantics` returns
`SemanticError::UnspecifiedSystemControl`. This is a limit on storage
facts, with no inference about an exception. The assembler's direct
control-flow check does not establish register availability.
See the [direction tests](../../crates/allegrex/tests/system_control.rs).

On [ERET](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf#page=42),
Status selects EPC or ErrorEPC. Only the selected address is consumed.
The return clears LLbit. [SC](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf#page=132)
samples LLbit and the source register before replacing the register
with the result. Its memory write depends on success. The
[FPU exception descriptions](https://github.com/Decompollaborate/rabbitizer/files/14950191/FPU-Instruction_Manual-English.pdf#page=58)
also admit exceptions on ABS.S and NEG.S. The profile reports
conditional accesses to the grouped exception state.

**Locations and flow.** Locations cover GPRs, HI, LO, admitted special and control
registers, FPRs and FCRs, VFPU scalar/vector/matrix and control locations, prefix
state, condition fields, accumulators, and symbolic memory. Register zero never
reports a write. VFPU prefix consumption and implicit condition or control effects
are explicit. A known prefix selects component reads and masked destination
writes. Each live [swizzle](https://pspdev.github.io/vfpu-docs/) must select a
component within its input width. Constant indices and unused positions do not
address the input. VCMP.FL and VCMP.TR need neither input, and predicates 8–15
need only VS. An unknown source on a consumed input narrower than four lanes
cannot establish that bound. It yields `ProhibitedPrefix`, as do unproven
swizzle-only or mask-only restrictions. Unrestricted unknown quad inputs and
unrestricted unknown destination masks give conditional lane effects.
[Prefix cases](../../verification/modes/psp_prefix.rs) check validity, effects
and successor context. Instructions for which prefixes have no effect preserve the
pending prefix stacks. Flow covers MIPS branches including likely forms, VFPU
branches, jumps, link-producing transfers, BREAK/SYSCALL trap boundaries, and
delay-slot execution or annulment. A point after an unanalyzed delay slot carries
unknown prefix context until sequence analysis composes the slot. A conventional
jump through the link register is not a dedicated return instruction.

See [VFPU register views and restrictions](allegrex-vfpu.md) for
rotated quads, repeat instruction overlaps, VHTFM destinations,
the VMMUL operand convention and prefix-sensitive component reads.

**References and classification.** Direct branches and jumps form code targets;
memory operations remain symbolic ISA accesses unless a separate value-analysis
layer refines them. Every word has an exact CPU/FPU/VFPU classification under the
declared profile.

**Semantic gate.** CPU, FPU, and VFPU manual-form denominators remain separate and
independent. The gate covers all 268 rows in the VFPU User's Manual prefix-validity
table in addition to VFPU operand grouping, prefix-state reads and writes, condition
codes, branch-likely slots, and implicit accumulator or control effects.

## R5900

Crate source for [`r5900`](../../crates/r5900/src/lib.rs)

**Profile boundary and state.** `R5900` covers the PS2 EE CPU, multimedia
extensions, COP0, COP1, and VU0 macro-mode COP2 forms in the declared manuals. A
direct code location is an aligned 32-bit EE address.

`MFC0` and `MTC0` with selector zero and register 24 or 25 encode the
named BPC or performance control transfers. Decoding chooses the named
form. Both spellings report the same storage, including for
`storage_relation` queries using `SystemControlRegister::Debug` or
`SystemControlRegister::Performance`. See [EE Core User's Manual,
Table 3-1](https://docs.alexrp.com/mips/ee.pdf#page=62) and
[the alias tests](../../crates/r5900/tests/cop0_aliases.rs).

Word moves to COP0, COP1 and COP2 read the low four GPR bytes.
The reverse writes eight bytes by sign extension. `QMFC2` and
`QMTC2` use all sixteen. On the EE, Random, BadVAddr, Cause and
PRId have no field writable by `MTC0`. BadPAddr is writable. Wired
resets Random and Compare clears the timer interrupt in Cause.
See [EE Core §3.2](https://docs.alexrp.com/mips/ee.pdf#page=64)
and the [transfer matrix](../../crates/r5900/tests/coprocessor_transfers.rs).

Use `Operands::TwoGeneral { destination, source }` for PEXT5 and PPAC5.
Both use `rd, rt`, require `rs = 0` and write all 16 bytes. PEXT5
reads the low halfword of each word. PPAC5 needs bits in every byte.
PLZCW uses the same Rust operand type with `rd, rs`, requires `rt = 0`,
and accesses only the low 64 bits. See the EE Core Instruction Set
Manual 6.0, pp. 202, 215 and 254, and the
[register-field tests](../../crates/r5900/tests/mmi_register_fields.rs).

A single instruction can report several disjoint ranges of one GPR or
product register. Packed extracts, copies, interleaves and shifts report
the selected bytes. Word-value restrictions also consume sign-extension
bytes. A variable shift uses the union over possible shift counts.
`PMTHL.LW` preserves the upper word of each doubleword in HI and LO.
`PHMADH` and `PHMSBH` clobber both product registers, including fields
with undefined results, without reading their old values. See
[EE Core, pp. 209–212 and 244](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf#page=209)
and the [byte masks](../../verification/modes/ee_bytes.rs).

For `CFC2` and `CTC2`, `VectorControlRegister::new` checks the selector.
`Instruction::new` also checks the direction and returns
`ConstructionError::InvalidVectorControlAccess` for a read of CMSAR1 (31)
or a write to MAC (17), TPC (26) or VPU-STAT (29). The decoder rejects
the same words with either interlock bit. A transfer permitted only
while VU0 is stopped remains encodable. This check cannot establish the
current state of either VU. See the [VU User's Manual 6.0, §5.1.3,
p. 201](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/VU_Users_Manual.pdf#page=201)
and [the direction matrix](../../crates/r5900/tests/vector_control.rs).

VU0 uses the [field operations and flags](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/VU_Users_Manual.pdf#page=39)
in §§3.3, 4 and 6. `VMR32.x` reads Y, then Y reads Z, Z reads W and W
reads X. A flag-setting FMAC operation replaces every MAC field, clearing
those of inactive units. Sticky status and clipping history read the prior
state. A full MAC view names the same storage as control register 17.
An empty destination suppresses per-field accesses. Address updates and
`VRNEXT` still update their independent state.

For `VLQD` and `VSQD` with VI00, the symbolic quadword offset is −1.
There is no resolved local-memory address. The [VU0 address map](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/VU_Users_Manual.pdf#page=18)
also includes VU1 registers. The 4 KiB RAM size alone cannot justify a
wrap to `0x0FF0`. See the [mask checks](../../verification/modes/vu_effects.rs)
and [storage comparisons](../../verification/modes/ee_storage.rs).

`PSRAH` and `PSRLH` preserve all five encoded shift bits. Counts 16–31
return `SemanticError::UndefinedHalfwordShift` and fail assembly. The
[EE Core manual, pp. 264 and 267](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf#page=264)
explicitly leaves those results undefined. `PSLLH` uses the low four
bits on p. 261 without that restriction. Word shifts use all five bits.

**Locations and flow.** Locations cover 128-bit GPR storage and its operand views,
HI/LO banks, SA, CP0 and performance state, FPRs and floating control, VU0 vector
floating and integer registers, ACC, scalar control values, vector status fields,
and symbolic memory. Register zero does not report a write. Packed operations,
vector lanes, accumulator effects, and memory-update forms expand to their
architectural locations. Interlocked instruction forms use the same static storage
facts as their non-interlocked counterparts; interlock timing is outside this
protocol. Flow covers normal and likely branches, link-producing transfers, jumps,
synchronous traps including SYSCALL/BREAK, ERET as a dedicated exception return, and
delay-slot execution or annulment. A conventional jump through the link register
remains an indirect jump.

**References and classification.** Direct branch and jump targets are code targets.
CPU and VU memory operands remain symbolic ISA accesses; a separate value-analysis
layer may refine them. Every word has an exact classification; reserved top-level,
COP, and vector encodings remain non-executable rejected results.

**Semantic gate.** CPU, EE multimedia, COP0, FPU, and VU0 macro-mode manual chapters
retain separate source-derived denominators. The semantic gate covers lane-level
reads and writes, accumulator and scalar control effects, both HI/LO banks,
conditional links, memory updates, and branch-likely slots.
