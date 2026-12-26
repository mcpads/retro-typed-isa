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
code, with wrap and any ARM fallthrough preserved. ARMv4T LDR pc requires a
word-aligned read, rejects a loaded low pair of 10 and keeps ARM state. Software
interrupts are synchronous trap boundaries. Return-looking operand patterns remain
jumps unless the architecture defines a dedicated return form.

**Flag effects.** A write can invalidate a known flag without supplying
a new constant. On ARMv4T, flag-setting MUL/MLA and Thumb MUL leave C
unpredictable. Long multiplies with S set also leave V unpredictable.
ARMv5TE preserves C and V on those forms. A data-processing exception
return restores the CPSR from the SPSR, so only an actual operand or
predicate, such as RRX or ADC, can require an incoming carry.
See ARM DDI 0100I A4.1.34–35, A4.1.40, A4.1.76 and A7 Thumb MUL.

**References and classification.** Branches produce code targets. PC-relative
references use the architectural PC bias and identify the bytes in storage. A word
transfer uses the aligned word. The effective address retains the low bits for
rotation on a load. Placed validation rejects a known odd halfword address. See
[ARM DDI 0100I](https://kib.kiev.ua/x86docs/ARM/ARMARMv5/DDI0100I.pdf) A2.8, A4 (BX
and LDR) and A7.1.19. ARM-state words have exact fixed-width classification. Thumb
BL pairs and rejected halfword classes require selector classification unless their
complete extent is source-proven.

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

**References and classification.** ARM words use exact classification and Thumb uses
selector classification under the same rules as ARM7TDMI. An encoding inherited from
the base implementation remains rejected if it is outside the exact ARM946E-S
profile.

**Semantic gate.** ARMv4T entries are revalidated against the ARM946E-S boundary,
and the ARMv5TE extension denominator is independently source-derived. Shared code
is not extension coverage.
