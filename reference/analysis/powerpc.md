# Gekko and PowerPC 750CL registers and memory

[CPU profile](../profiles/powerpc-gekko-750cl.md) · [Register values](registers.md) · [Memory policies](memory.md) · [Worked example](../../crates/program-analysis/examples/checked_powerpc_memory.rs)

Enable `powerpc-gekko-750cl` in `program-analysis`. Choose `PowerPcGekko`
or `PowerPc750Cl` from `powerpc_gekko_750cl`. Both use `AnalysisPoint::new(pc)`
with a word-aligned `u32` PC. The selected CPU still validates each typed
instruction. In particular, Gekko rejects the additional 750CL BAT selectors.

Use `RegisterAnalysis::analyze_with_inputs` for one entry, then inspect
`memory_operands` at a graph index. Use `memory_cases` to distinguish finite
choices, such as two GQR values reaching a store. `verify_memory` checks all
reachable alternatives against the supplied read and write permissions.
`Image::prepare` also checks the whole inventory and `verify` protects its
bytes against writes.

## Inputs and register effects

- `Location::GeneralRegister` accepts all 32 GPRs, including r0, as constants
  or symbolic entry bases. Only a zero **RA field** in a non-update memory
  form, ADDI or ADDIS supplies literal zero. RB, ADDIC and store data can
  read the actual r0. The signed displacement or index is added to the
  incoming base modulo 2³². The policy rejects an extent whose last byte
  would exceed `u32::MAX` with `Error::Overflow`.
- Successful update forms write this effective address to RA. A load that
  overwrites its own base without update loses the old constant. Data from
  memory is unknown. ADD, ADDI, ADDIS, ADDIC, ADDIC., ORI, ORIS and the OR
  register copy support address construction.
- `Location::SpecialPurposeRegister` supports `Link`, `Count` and `Xer`.
  Moves to and from LR and CTR propagate values. Link writes PC + 4, and a
  branch testing the decremented CTR writes its previous value minus one.
  These facts do not describe a callee's return state.
- Bind a whole GQR with `Location::QuantizationRegister`. MTSPR writes
  through SPR 912–919 update this view. Whole XER and GQR writes only
  establish constants when the source is known and reserved bits are clear.
  The separate XER byte-count view can survive other XER field writes.

## Branch conditions

Call `analysis.guarded()` on a register analysis. The four bits of CR0
are automatic, even with an empty location list. Assignment number
`8*LT + 4*GT + 2*EQ + SO` uses the actual nibble. Individual bits of
any field can be tracked or bound to 0 or 1 as
`Location::ConditionBit(ConditionRegisterBit::new(bi).unwrap())`.
BI is numbered from the left. For instance, EQ in CR6 is bit 26.
Include the bit in the tracked locations for a test outside CR0.
Entry constants constrain the first arrival only.

- Track CTR for count tests. BC and BCLR decrement before testing when
  requested, even on a condition miss. BCCTR never decrements. LK writes
  the sequential address on either outcome. `branch_taken` reports the
  decision without creating edges through indirect targets or calls.
  They remain opaque exits. Check their continuations separately.
- CMP, CMPL, CMPI and CMPLI copy SO from XER. Bind the whole XER for
  a known SO. Comparisons to CR0 retain exactly one of LT, GT and EQ,
  even with unknown operands. Other fields retain individual bits and
  may lose correlations at joins.
- The guarded analysis evaluates CR Boolean operations, MCRF, MTCRF,
  MCRXR and selected record results (ANDI., ANDIS., ADDIC., ADD, SUBF,
  AND, OR and XOR with recording). Unknown writes forget affected bits.
  An overflow-enabled record does not reuse an old SO as the new value.

See [executable cases](../../crates/program-analysis/tests/power_guards.rs)
and the [independent comparison](../../verification/branch-conditions.md#powerpc).

## Data operands

The contract assumes successful, big-endian accesses to ordinary data storage.
The caller supplies the address windows, permissions and any required feature,
cache, privilege and translation settings. The profile does not establish
RAM placement, page permissions, exception handling, or device behavior.

| Operation | Bytes and required alignment |
| --- | --- |
| Ordinary integer and byte-reversed | 1, 2 or 4 bytes, any address |
| Floating loads and stores, including STFIWX | 4 or 8 bytes, word-aligned |
| LWARX and STWCX. | 4 bytes, word-aligned. The conditional store always needs write permission. |
| LMW and STMW | 4 bytes per register through r31, word-aligned |
| DCBZ and DCBZ_L | Conditional write of the 32-byte block containing the effective address, with its low five bits cleared |
| DCBZ only | A second conditional write for a displaced dirty line, with an unresolved old tag |

See [Gekko §4.5.6](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=175)
and [750CL pp. 174–175](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=174).
The reservation outcome and the cache line's physical residency remain unknown.
The first DCBZ operand reports the selected block. The second yields
`Unresolved` even if every byte is writable. A locked DCBZ_L has no such
external victim. Its one addressed block must still be writable.
See [Gekko §3.5.1](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=143)
and [750CL §9.2.2](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=324).

### Paired-single quantized transfers

W = 0 selects two elements and W = 1 selects one. The selected GQR's
`LD_TYPE` (IBM bits 13–15) controls loads. `ST_TYPE` (bits 29–31) controls
stores. Scale fields affect values only. Type 0 selects 4-byte floats and
requires word alignment. Types 4 and 6 select bytes, and types 5 and 7 select
2-byte integers. All four integer types permit odd addresses. Missing GQR
input yields `Unresolved` and reserved types 1–3 yield `Unsupported`.
See [750CL tables 2-19 and 2-20](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=77)
and [Gekko GQR layout](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=78).

### Strings

LSWI and STSWI use 32 bytes when NB is encoded as zero. LSWX and STSWX
use `XER[25:31]`. Supply either raw XER or the 0–127 value of
`Location::IntegerExceptionField(IntegerExceptionField::StringByteCount)`.
A missing count leaves the operand unresolved. Conflicting known views are
unsupported. Zero removes the memory operand even if the address is unknown.
LSWX can still invalidate a GPR. Nonzero indexed transfers retain the
original conditional occurrence. A load range covering RA or RB, even a
suppressed RA of zero, is rejected. See [Gekko LSWX](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=449).

A string starting off a word boundary must fit one 4 KiB page. A word-aligned
string must fit one 256 MiB segment. See [Gekko §2.3.4.3.8](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=105)
and [750CL p. 103](https://fail0verflow.com/media/files/ppc_750cl.pdf#page=103).

## Mapping limits

`PreparedImage::map_storage` prepares fixed windows. Its returned
`MappedImage::verify` checks writes through declared aliases.
A fixed map rejects explicit translation changes anywhere in the supplied
inventory, including MSR and segment writes, BAT or SDR1 writes, TLB changes
and exception entry or return. It conservatively rejects TLB synchronization
and writes to external, hardware implementation, cache, write-pipe or DMA
controls. Ordinary logical queries cannot establish a physical mapping.

ECIWX and ECOWX use external storage. Cache operations other than block zero
and writes to [DMA_L](https://doc.kodewerx.org/documents/gekko_user_manual.pdf#page=77)
also remain `Unsupported`, even with a grant covering the entire address space.
The analysis does not simulate asynchronous DMA or cache traffic.
