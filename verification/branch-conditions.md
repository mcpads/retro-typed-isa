# Checking conditional control

[Public queries](../reference/analysis/guarded.md) · [Profile boundaries](guarded-coverage.md) · [Analysis stream](analysis.md)

Run `verification/check.sh analysis` and `verification/check.sh kani profiles`.
Expected rows come from Lean. The Rust receivers independently choose raw
instructions and inputs, check placement and query the public solver. A
successful comparison establishes the listed observations on the fixtures.
Normal completion, initial register contracts and stable memory remain
assumptions throughout.

## PowerPC

The [model](lean/Proofs/PowerGuards.lean) reads the IBM BO table as
conditions on the incoming count. For every 32-bit count it proves agreement
with the decrement-first pseudocode and independence from prediction.
It relates the LT, GT, EQ and SO positions to integer order and tests the
fallthrough store against a missing byte. See the [Gekko manual, BC through
CMPLI](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=359)
and [750CL §2.3.4.4](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=109).

The [768 cases](lean/AnalysisInputs/PowerGuards.lean) use both processors,
CR0 and CR6, eight comparison inputs, CTR values 0, 1 and 2, and eight
conditional BO classes. Each class has both prediction settings across
the fields. The [receiver](compare/analysis/power_guards.rs) compares the
incoming mask, selected bit, new count, branch direction, reachability and
last-byte denial. It also checks the solver's certificate and the prepared
image. [Three symbolic checks](../crates/program-analysis/src/guarded/powerpc/proofs.rs)
cover missing BO inputs, the CR truth tables with aliased sources and
the signed and unsigned immediate comparisons.

## VR4300 and R5900

[NEC Chapter 16](https://datasheets.chipdb.org/NEC/Vr-Series/Vr43xx/U10504EJ7V0UMJ1.pdf#page=388)
and [EE Core pp. 30–45](https://docs.alexrp.com/mips/ee_insns.pdf#page=30)
specify ordinary and likely branches and links. The
[model](lean/Proofs/WideBranches.lean) treats each unknown half of a
doubleword as an independent variable. For distinct sources it proves
each admitted decision has concrete witnesses and conversely. Signed
order uses attainable extrema, equality uses a common completion.
A VR word embeds injectively and retains its signed value. The store
policy holds exactly when all possible paths have their required grants.

The [352 cases](lean/AnalysisInputs/WideBranches.lean) use 16 encodings,
six input pairs per VR profile and ten EE pairs. The
[receiver](compare/analysis/wide_branches.rs) checks direction, slot and
continuation reachability, link, and four permissions for two consecutive
stores. An external linked arm ends after the slot. Each policy goes
through the solver, a supplied certificate and a prepared image.
[Symbolic checks](../crates/program-analysis/src/guarded/mips/wide_proofs.rs)
use 64-bit masks, biased signed order and the full VR extension.
For MOVZ and MOVN (EE pp. 87–88), a fourth check hides arbitrary halves
of three concrete registers. It verifies the production word selector
for every alias pattern, including r0. The [placed tests](../crates/program-analysis/tests/r5900.rs)
exercise decoding and both destination words separately.

In isolated controls the model rejected low-only equality and a changed
slot rule. The receiver caught an inclusive VR BGTZ, low-only EE equality,
a sign read from bit 31, a PC+4 link and execution of an annulled slot.
Restoring the sources recovered all 352 matches.

## 80386

[Intel Table 3-2](https://www.scs.stanford.edu/05au-cs240c/lab/i386/s03_05.htm)
and [Appendices C and D](https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=419)
give the status bits and conditional tests. The JLE entry in the
[short opcode table](https://www.scs.stanford.edu/05au-cs240c/lab/i386/Jcc.htm)
uses a conjunction. Table 3-2, JNG and the complement of JG agree on
`ZF || (SF != OF)`. Include both equality and strict less-than cases.

The [Lean definitions](lean/Proofs/I386Guards.lean) specialize signed
and unsigned order to CMP and check the sixteen selectors on arbitrary
flags. The [LOOP](https://www.scs.stanford.edu/05au-cs240c/lab/i386/LOOP.htm)
proof relates the old count to a modular decrement and preserves all
bits outside the selected count. The [1,088 cases](lean/AnalysisInputs/I386Guards.lean)
comprise 768 CMP / SETcc BH / Jcc sequences and 320 LOOP variants or
counter-zero tests. The [receiver](compare/analysis/i386_guards.rs) uses
different CS, DS and FS bases and opposite CS.D and SS.B. It checks
both masks, partial register updates, decisions, reachability, and a
store with and without its last byte, including certificate replay.

[Two symbolic checks](../crates/program-analysis/src/guarded/i386/proofs.rs)
cover widened sums and differences with carry at three widths, low-byte
parity and high-byte replacement for every selector. The placement checks
and model assume stable descriptors. They make no claim about exceptions,
page permission hardware or the values returned by loads.

In temporary copies the JLE conjunction and testing the original LOOP
count both broke Lean proofs. The receiver detected those two errors
in Rust as well as full-width parity, ignoring 67h, writing BL for BH
and using DS for FS. The unchanged build matched all 1,088 cases again.
