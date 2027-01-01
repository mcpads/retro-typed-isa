# Checking register and memory operands

[Choosing a profile](../guides/operand-profiles.md) · [Analysis stream](analysis.md) · [Symbolic checks](analysis-kani.md)

Run `verification/check.sh analysis` for the comparisons and
`verification/check.sh kani profiles` for the 17 symbolic checks.

The six opt-in packages add 2,192 comparisons. Lean starts with instruction
fields, arithmetic and byte permissions. The Rust receivers reconstruct
the cases independently and use the public analysis operations. A row
must match on inputs as well as results. Model theorems quantify over
their stated domains. The rows sample the connection to Rust.

| Model | Cases | Rust receiver | Rows |
| --- | --- | --- | ---: |
| [V810](lean/Proofs/V810Operands.lean) | [520 memory, 264 registers](lean/AnalysisInputs/V810Operands.lean) | [V810](compare/analysis/v810_operands.rs) | 784 |
| [TLCS-900/H](lean/Proofs/TlcsOperands.lean) | [174 memory, 84 registers](lean/AnalysisInputs/TlcsOperands.lean) | [TLCS-900/H](compare/analysis/tlcs_operands.rs) | 258 |
| [VR4300 and R5900](lean/Proofs/MipsOperands.lean) | [201 memory, 57 other](lean/AnalysisInputs/MipsOperands.lean) | [MIPS](compare/analysis/mips_operands.rs) | 258 |
| [Gekko and 750CL](lean/Proofs/PowerOperands.lean) | [584 memory, 40 registers](lean/AnalysisInputs/PowerOperands.lean) | [PowerPC](compare/analysis/power_operands.rs) | 624 |
| [80386](lean/Proofs/I386Operands.lean) | [144 memory, 68 registers](lean/AnalysisInputs/I386Operands.lean) | [Operands](compare/analysis/i386_operands.rs) | 212 |
| [Segmented image](lean/Proofs/SegmentImage.lean) | [56 mapped writes](lean/AnalysisInputs/SegmentImage.lean) | [Image](compare/analysis/segment_image.rs) | 56 |

## Access order and permissions

[OperandPolicy](lean/Proofs/OperandPolicy.lean) relates the first denial
to coverage of every byte. A conditional write still needs permission.
The [inputs](lean/AnalysisInputs/OperandPolicy.lean) and
[receiver](compare/analysis/operand_policy.rs) compare ordered pieces,
direction, conditionality, exact spans or errors and five decisions.
The policies grant both directions, deny writes, deny reads, remove the
last byte of the final piece if known, or protect byte zero against writes.
An unresolvable piece fails even under the first policy.

- [V810](../reference/analysis/v810.md) has 560 pieces, including both
  directions of CAXI. The cases distinguish 240 known spans, 240 unsupported
  I/O pieces and 80 unknown addresses.
- [TLCS-900/H](../reference/analysis/tlcs900h.md) keeps pointer arithmetic
  separate from the 24-bit bus. The model supplies only XIX, XIY, XIZ and
  XSP. Twelve rows have no memory effect. The other rows give 199 pieces,
  including 14 conditional ones. The `stack_opcode` theorem checks the
  opcode fields for every register selector. In particular `3E` pushes
  XIZ and `4E` pops IZ.
- [VR4300](../reference/analysis/vr4300.md) and
  [R5900](../reference/analysis/r5900.md) include 18 address chains and
  five EE external-operation cases. The other 57 rows check 28 floating
  register effects, 14 register views, nine image placements and six
  ADDIU inputs. An undefined register half invalidates a fact even when
  the memory read covers only four bytes.
- [PowerPC](../reference/analysis/powerpc.md) varies the GQR type, element
  count, alignment and XER count. For LSWX starting at r8, byte 109
  reaches the address register r3. Counts 108, 109 and 127 test the
  boundary and wrap through r0. DCBZ and DCBZ_L share a selected block.
  The former additionally requires a possible displaced line with no
  established address. A grant covering all addresses still fails for it.

## 80386

[Segment inputs](../reference/analysis/i386.md) distinguish CS.D, operand
size, address size and SS.B. XLAT uses the unsigned low byte of EAX. A
push at ESP = 0x10002 distinguishes 16-bit SP wrap from a 32-bit borrow.

The image theorem assumes valid placement and an authorized write. For
an arbitrary partial map to storage keys it equates coverage and separation
with coverage and preservation for every old memory and every update.
A shared key admits a concrete change from 00 to FF.

For two- and four-byte A3 stores, each written byte is mapped in turn to
each instruction byte, a detached NOP, protected data, a hole, fresh storage
or an equal offset in another space. Twelve cases pass and 44 fail.
Removing write coverage, keeping only the first write byte or skipping
the last protected byte breaks the theorem and changes 6, 26 or 6 rows
respectively. The checks assume stable descriptors and storage mappings.
They do not establish paging, device semantics or execution on a machine.

## Symbolic domains

| Rust harnesses | Count | Checked operations |
| --- | ---: | --- |
| [V810](../crates/program-analysis/src/memory/v810/proofs.rs) | 3 | Scalar alignment, search words and cache image extent |
| [TLCS-900/H](../crates/program-analysis/src/memory/tlcs900h/proofs.rs) | 2 | Signed register index and stack frame bytes on the bus |
| [VR4300](../crates/program-analysis/src/memory/vr4300/proofs.rs) | 3 | Virtual window, effective bytes, word and doubleword addition |
| [R5900](../crates/program-analysis/src/memory/r5900/proofs.rs) | 3 | Little-endian merge, EE and COP2 quadwords, signed word input |
| [PowerPC](../crates/program-analysis/src/memory/powerpc/proofs.rs) | 3 | Zero base and r0 index, GQR choices, string boundaries |
| [80386](../crates/program-analysis/src/memory/i386/proofs.rs) | 3 | Segment extent, BP+SI and scaled index with base |

The harnesses check local decisions with symbolic inputs. Graph traversal,
allocation and the complete set of opcode combinations remain outside
these claims.
