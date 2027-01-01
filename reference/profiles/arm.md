# ARM7TDMI and ARM946E-S

[Profile matrix](../../PROFILE_SEMANTICS.md#profile-matrix) · [Rust types](../../guides/setup.md#choose-a-profile-type) · [Static semantics](../../SEMANTICS.md)

## ARM7TDMI

Crate source for [`arm7tdmi`](../../crates/arm7tdmi/src/lib.rs)

**Profile boundary and state.** `Arm7TdmiArm` and `Arm7TdmiThumb` are separate
little-endian profiles. Direct code locations carry both address and instruction-set
state when they cross a profile boundary. ARM locations require four-byte alignment.
Thumb locations require two-byte alignment, with a four-byte requirement for BX PC.

**Locations and flow.** Locations cover physical banked and unbanked R0-R14 storage,
CPSR fields, the current SPSR where defined, symbolic memory, and register lists
expanded into physical accesses. Current processor mode is explicit semantic context
and is never guessed when selecting banked registers. Condition codes make non-PC
accesses conditional. Any instruction that writes PC, including data processing,
loads, block transfers, branches, BL, and BX, contributes control flow rather than
an ordinary PC write. BX with a general register retains its runtime state-selection
rule. BX PC transfers directly to ARM state at PC + 8 in ARM code or PC + 4 in Thumb
code, with a 32-bit PC read. ARMv4T LDR pc requires a
word-aligned read, rejects a loaded low pair of 10 and keeps ARM state. Software
interrupts are synchronous trap boundaries. Return-looking operand patterns remain
jumps unless the architecture defines a dedicated return form.

**Branch placement.** `AnalysisPoint::relative_branch_target` checks
the final signed sum of instruction address, pipeline bias and offset.
Thumb BLX rounds the target down to a word. Placed operations reject
a target outside the 32-bit address space, a split branch pair crossing
its end, or actual sequential execution past the final instruction.
A possible failed predicate counts as sequential execution. Prefetch
and an unconditionally taken register transfer do not. See DDI 0100I
A2.7, A4.1.5 and A7.1.13–14, .17, plus DDI 0100E, Address space.

**Flag effects.** A write can invalidate a known flag without supplying
a new constant. On ARMv4T, flag-setting MUL/MLA and Thumb MUL leave C
unpredictable. Long multiplies with S set also leave V unpredictable.
ARMv5TE preserves C and V on those forms. A data-processing exception
return restores the CPSR from the SPSR, so only an actual operand or
predicate, such as RRX or ADC, can require an incoming carry.
See ARM DDI 0100I A4.1.34–35, A4.1.40, A4.1.76 and A7 Thumb MUL.

**Status and bank selection.** MSR accepts the same nonempty field
mask for register and immediate operands. The ARM7TDMI summary lists
the immediate flag form. The full encodings are given in
[DDI 0100E A4-62](https://git.gnumonks.org/cgit/openpcd/plain/hardware/DDI0100E_ARM_ARM.pdf?id=d60b7ba4bd0284ca3f1919835face2234c63f928)
and DDI 0100I A4.1.39. Both profiles use
`arm7tdmi::StatusLayout::msr_semantics` through `StaticSemantics`.
The allocated flag bits differ by Q. Both skip the unallocated x and s
bytes. `Location::PrivilegedControl` covers I, F and mode bits, excluding
T. Defined CPSR writes keep ARM state. User mode ignores control writes.
A privileged immediate can select a known bank. An uncertain mode
or predicate keeps alternative outcomes unresolved.

Semantic analysis rejects a known invalid status immediate or a
requirement for an exception mode in User or System mode. This
includes SPSR transfers, data-processing exception returns, and
LDM/STM with the S bit. An unknown mode keeps symbolic saved status,
which can overlap a known exception bank. See the
[ARM7TDMI programmer’s model, sections 2.5–2.7](https://documentation-service.arm.com/static/5f4786a179ff4c392c0ff819).

**References and classification.** Branches produce code targets. PC-relative
references use the architectural PC bias and identify the bytes in storage. A word
transfer uses the aligned word. The effective address retains the low bits for
rotation on a load. Placed validation rejects a known odd halfword address. See
[ARM DDI 0100I](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf) A2.8, A4 (BX
and LDR) and A7.1.19. ARM-state words have exact fixed-width classification. Thumb
BL pairs and rejected halfword classes require selector classification unless their
complete extent is source-proven.

**Generic coprocessor transfers.** MCR writes CRn and cannot use PC.
MRC reads CRn and can update NZCV via R15. The same rules apply
to MCR2 and MRC2 on ARM946E-S. `Coprocessor::transfer_selectors` exposes
both possible roles of CRm as conditional accesses. Device behavior
and command acceptance remain external.
`IndexMode::CoprocessorUnindexed` represents P=0, U=1, W=0 on
LDC/STC and LDC2/STC2. The `offset_words` field preserves the raw
option byte in this case. The memory offset is zero and the base
is unchanged. See DDI 0100I A4.1.19, .32, .36, .96 and A5.5.

**Pre-v6 operand limits.** Both profiles reject PC in register-controlled
shifts, as an address offset register or as the first operand of Thumb
CMP (3). Thumb MUL needs distinct registers. STM with write-back,
including Thumb STMIA, rejects storing its base unless it is the lowest
register in the list. The stored base value would be unpredictable even
when the addresses are known. Thumb LDMIA may load its base.
See DDI 0100I A5.1–3 and A7.1.23, .27, .45 and .57.
The [Thumb multiply example](../../verification/arm-multiply.md) explains
the rejected squares, a valid register copy and the ARM-state alternative.

[Thumb PUSH and POP](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a)
(A7.1.49–50) use `MemoryAddress::ArmBlock` with the selected R13
bank, just like STMDB SP! and LDMIA SP!. The old `Stack` variant
cannot express this distinction. `BlockAddressing::first_byte_offset`
takes the byte length and returns the displacement of the lowest word.
Blocks with distinct bases have unknown memory overlap.

**Semantic gate.** ARM and Thumb instruction tables have separate denominators. The
gate covers predication, banked and status registers, register-list order,
PC-as-operand rules, memory writeback, interworking, and every PC-writing form.

## ARM946E-S

Crate source for [`arm946e-s`](../../crates/arm946e-s/src/lib.rs)

**Profile boundary and state.** `Arm946EsArm` and `Arm946EsThumb` extend the ARMv4T
profiles only with ARMv5TE forms admitted by the processor scope. They do not widen
to ARMv5TEJ or ARMv6. Code locations and interworking targets follow the ARM7TDMI
design.

**Locations and flow.** Source-identical ARMv4T forms may reuse location types and
semantic helpers under the same explicit processor-mode context. ARMv5TE DSP status
effects, enhanced multiply forms, doubleword transfers, CLZ, BKPT, BLX, and admitted
coprocessor forms receive explicit entries. BLX carries its direct or indirect
instruction-set-state transition, and BKPT is a synchronous trap boundary.
A debug override can take over an [ARM BKPT](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf#page=164)
or [Thumb BKPT](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf#page=540). Without that override, Prefetch Abort
entry saves CPSR to SPSR_abt, installs LR_abt and updates CPSR. These
four accesses are conditional even for the unpredicated encodings.
The boundary leaves debug disposition and vector selection open.

**References and classification.** ARM words use exact classification and Thumb uses
selector classification under the same rules as ARM7TDMI. An encoding inherited from
the base implementation remains rejected if it is outside the exact ARM946E-S
profile. Placed decode, encode and static analysis share inherited
alignment checks, including Thumb BX PC and ARM LDR pc. A known
PC-relative LDRD or STRD address must be eight-byte aligned on this
pre-v6 processor (DDI 0100I A4.1.26 and .102). Register-dependent
addresses remain symbolic.

**Semantic gate.** ARMv4T entries are revalidated against the ARM946E-S boundary,
and the ARMv5TE extension denominator is independently source-derived. Shared code
is not extension coverage.
