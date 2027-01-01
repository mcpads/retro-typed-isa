# Checking conditional control

[Public queries](../reference/analysis/guarded.md) · [Profile boundaries](guarded-coverage.md) · [Analysis stream](analysis.md)

Run `verification/check.sh analysis`, `verification/check.sh kani analysis`
and `verification/check.sh kani profiles`.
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

## V30 and V30MZ

[NEC V Series U11301E, BCWZ, DBNZ and Appendix A](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=82)
and [V30MZ A13761E, instruction list](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=77)
use CW for CX. The [model](lean/Proofs/NecGuards.lean) relates tests on
the incoming word to a modular decrement. It checks a word store at
FFFF:000F byte by byte on a 20-bit bus. The two CPUs share the arithmetic
flag specification with the 80386. Their counter and address models differ.

[592 rows](lean/AnalysisInputs/NecGuards.lean) cover both profiles,
16 conditions on byte and word comparisons, and four counter branches
under both equality outcomes. The [receiver](compare/analysis/nec_guards.rs)
checks arrival, flags, counter and three grants including each missing byte.
[Symbolic checks](../crates/program-analysis/src/guarded/v30/proofs.rs)
cover Jcc, counter gates and a byte ADC or SBB with a known sibling.
[Graph tests](../crates/program-analysis/tests/v30_string_graph.rs) also
distinguish offset wrap from bus wrap and check zero-count repeats.

Temporary faults changed the signed less-or-equal test, the tested count,
the written count, JCXZ, and the second bus span. The receiver rejected
each. Reversing the model's count change or dropping a byte from the
permission test broke Lean checks.

## V810

[NEC U10082E, Tables 5-9 and 5-10](https://files.virtual-boy.com/download/978644/u10082ej1v0um00.pdf#page=59)
supply the Bcond and SETF selectors. The [model](lean/Proofs/V810Guards.lean)
proves the ten comparison predicates against 32-bit integer order, maps the
PSW bits and proves that bit 4 of SETF is ignored.
[896 observations](lean/AnalysisInputs/V810Guards.lean) use 16 PSW inputs
and twelve CMP pairs across all 32 immediate fields. The
[receiver](compare/analysis/v810_guards.rs) checks SETF, reachability,
the branch when conditional and a word store with three or four bytes
granted. [Symbolic checks](../crates/program-analysis/src/guarded/v810/proofs.rs)
use PSW bit positions, widened subtraction and an extra shift bit.

Temporary changes to PSW layout, LE, CMP order, immediate extension, SETF
and store width failed the comparison. Changing the model's carry source,
retaining the ignored bit or omitting the final byte broke theorems.

## TLCS-900/H

[Toshiba CPU900H-44, -61/62 and -77](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=5)
give the predicates, CP order and DJNZ. [JR and JRL](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=5)
test the incoming flags. [SCC, XOR and ZCF](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=24)
determine the materialized value, parity and inverted zero input to carry.
The [model](lean/Proofs/TlcsGuards.lean) proves comparison order, upper
register preservation, counter wrap and the two possible long parity
outcomes. [Three symbolic checks](../crates/program-analysis/src/guarded/tlcs900h/proofs.rs)
cover condition fields, parity and the previous bank's counter.

The [816 cases](lean/AnalysisInputs/TlcsGuards.lean) include 768 CP,
SCC and relative branch combinations, 22 XOR results, 20 DJNZ examples
and six conditional CALL or RET operations crossing the 24-bit bus end.
The [receiver](compare/analysis/tlcs_guards.rs) uses an initial RFP of 3,
both long and short branches and a bank change to 0.
[Additional tests](../crates/program-analysis/tests/tlcs900h/guards.rs)
include JP, unknown banks, POP F and incoming carry contracts.

For [JP and CALL with automatic updates](../reference/profiles/tlcs900h.md#branches-with-automatic-address-updates),
`TlcsGuards.branch_update_agreement` compares updating on address calculation
with updating on a taken transfer. For a signed step of at most four bytes,
the two addresses agree on the 24-bit bus for every flag assignment exactly
when the step is zero or the condition code is 8. This establishes the
boundary of agreement. It does not select the behavior of a physical CPU.
The [Kani check](../crates/tlcs900h/src/semantics/effects.rs) checks the
typed admission rule with symbolic selectors, steps, transfer types and
conditions. The [public API tests](../crates/tlcs900h/tests/branch_updates.rs)
separately check byte preservation, the diagnostic and checked assembly.

Swapping CP operands, inverting SCC, using low-byte parity, fixing long
parity, selecting the current bank, testing the old count, copying Z
directly or omitting the low bus span each failed in a temporary copy.
The Lean checks rejected a saturating counter, a single long parity
outcome and a non-inverting ZCF.
