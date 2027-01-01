# Condition cases by profile

See [how the comparison works](conditions.md) and the [Kani domains](condition-kani.md).
The checks start from bytes and examine the public static facts. For
each short branch below, vary all 256 signed fields at PC 1000h,
including operand identity and both edges where applicable. Scale the
field by two on SuperH, V810 and Thumb. The address comparison covers
additional placements. Other instructions use PC zero unless specified.
A profile can report one read for a whole flag register.

## Status branches

| Reference | Public case |
| --- | --- |
| [6502 flag branches](https://www.masswerk.at/6502/6502_instruction_set.html), [W65C816](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=32), [HuC6280](https://raw.githubusercontent.com/MiSTer-devel/TurboGrafx16_MiSTer/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf#page=24) | [All eight opcodes](compare/conditions/classic.rs) on RP2A03, all four native M/X pairs and emulation in bank 3 on W65C816, and all three T states on HuC6280. Both HuC6280 edges clear T. |
| [SM83 JR](https://rgbds.gbdev.io/assets/files/gbz80.7-63d4ec3694f19531346225eb92e94cf1.pdf#page=10), [Zilog JP](https://www.zilog.com/docs/z80/um0080.pdf#page=298) | [SM83 JR](compare/conditions/classic.rs) with NZ, Z, NC and C. Z80 JP varies all 65,536 destinations and adds PO, PE, P and M. Check the separate Z80 `flag_test` API. |
| [SH-2](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=165), [SH-4](https://www.renesas.com/en/document/mas/sh-4-software-manual) | [BT, BF, BT/S and BF/S](compare/conditions/superh.rs) include all four SH-4 PR/SZ profiles. All read T. Both /S outcomes execute the slot. |
| [MC68000 Scc and Table 3-19](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=276) | [Scc D0–D7](compare/conditions/selectors.rs) in user, supervisor and unknown privilege. All 16 conditions, including true and false, write the low byte on every path. |
| [NEC V810 Bcond](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=59) | [All 16 selectors](compare/conditions/selectors.rs) cover every even displacement. Selector 5 is unconditional. Selector 13 is a NOP with the original displacement bits. |
| [Toshiba CPU900H-44](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=5), [JR](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=5) | [TLCS-900/H JR](compare/conditions/selectors.rs) in bank 3. Only the constant false and true selectors skip reading the flags. The Rust accesses must name exactly the individual input bits from S, Z, C and P/V. |

## NEC V30, V30MZ and 80386

[Short Jcc](compare/conditions/x86.rs) covers opcodes 70h through 7Fh,
all signed displacements at 1234h:1000h with interrupts enabled. Exercise both NEC
profiles separately and all four code and stack size pairs on 80386.
For NEC, check the flag reads and edges from [both analysis paths](compare/nec.rs)
against the same model.
See the [V-Series manual](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=48)
and [V30MZ condition table](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=77).

The [80386 PRM Jcc table](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=316)
prints an AND in the 7Eh JLE entry. It conflicts with the complement
of 7Fh JG. The [Intel IA-32 instruction reference](https://users.ece.utexas.edu/~patt/20s.382N/handouts/x86%20Instruction%20Set%20Reference.pdf#page=400)
gives `ZF || (SF != OF)`. Use that disjunction. For example, equality
with SF and OF both clear must satisfy JLE. Checking the three input
flags alone cannot distinguish the two formulas.

## ARM7TDMI and ARM946E-S

[ARM B](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a#page=161)
uses conditions 0–14 and displacement +4.
[Thumb B](https://www.ece.uvic.ca/~ece255/lab/docs/ARM7-TDMI-manual-pt3.pdf#page=40)
uses conditions 0–13 and all short fields. Call [each profile's decoder](compare/conditions/arm_branch.rs)
in IRQ mode. For [ARM946E-S CLZ](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a#page=175)
vary both operands over R0–R14, including aliases, for all 15 conditions
and seven defined processor modes. The condition inputs are unconditional.
The data read and write depend on execution.

[ArmBanks](lean/Proofs/ArmBanks.lean) proves when the same register
name denotes one physical location in two modes. Use the
[register organization](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a#page=44)
to [check the API](compare/conditions/arm_banks.rs) at all 112
mode/register pairs and all ordered pairs of those locations. User
and System share every register. Exception modes have their own SP
and LR. Only FIQ has private R8–R12. The model excludes unknown modes
and does not resolve the runtime value of the PC.

## MIPS equality branches

[EqualityBranch](lean/Proofs/EqualityBranch.lean) characterizes feasible
decisions for any register file with a constant zero and at least 32
values. All-zero values witness equality. Register numbers themselves
witness inequality when the names differ. Checking which paths can
execute the slot distinguishes mandatory execution, annulment only
on fallthrough and a slot that cannot run.

[Compare](compare/conditions/mips.rs) all 32 × 32 source fields for
[PS1 BEQ and BNE](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=225)
and include the likely forms on [Allegrex](https://pages.hmc.edu/jspjut/class/f2013/e155/docs/MIPS32InstructionSet.pdf#page=68),
[VR4300](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=400)
and [R5900](https://raw.githubusercontent.com/DarrenRainey/PS2-Programming-Docs/master/EE_Core_Instruction_Set_Manual.pdf#page=31).
The displacement is +8. Check both FR profiles on VR4300 and low
64-bit reads on R5900. Exclude the constant r0 from the set of
caller-supplied inputs. On Allegrex start with inactive VFPU prefixes.
An annulled slot must preserve them.

## Gekko and PowerPC 750CL

[Motorola table 4-20](https://bitsavers.trailing-edge.com/components/motorola/PowerPC/2001_MPCFPE32B_PowerPC_Programming_Environments_Manual_Rev_2.pdf#page=173)
defines the CR test and the count test after decrement. The [Lean
proof](lean/Proofs/FlagTests.lean) checks the nine rows against the
bit equations and relates a zero after decrement to an initial CTR
of one. The receiver checks all four decisions per BO independently
of the input masks. [Compare both profiles](compare/conditions/power.rs)
at PC 1000h with displacement +8, every BO and BI field and both values
of AA and LK. Use the same [word and byte checks](compare/power_words.rs)
as the address comparison. Check CR bit selection, CTR read and update, LR write,
target, fallthrough and link. The two input bits in the model are the
selected CR bit and whether the decremented count is zero.

The [profiles](risc.md#gekko-and-powerpc-750cl) preserve raw fields.
The checks cover their treatment of ignored bits. The static facts
do not expose the outcome for concrete CR and CTR values, or establish
hardware behavior for reserved encodings.
