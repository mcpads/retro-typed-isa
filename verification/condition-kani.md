# Symbolic checks of conditions

Use `verification/check.sh kani` with one group name, or omit the group
to run all of them. Each harness checks the Rust path named below.
The [public byte comparisons](condition-profiles.md) supply complementary
coverage of selectors, operands and modes. [Input masks](predicates/inputs.rs)
used by Kani are checked against the [Lean truth tables](conditions.md).
Loop unwinding assertions remain enabled.

## core

- [ARM7TDMI](kani/branch/arm.rs) checks all NZCV assignments on all
  defined MOV immediate, B and BL condition fields, and Thumb B with
  fields 0–13. The [placement checks](addresses.md#kani-domains)
  vary the PC independently. The typed Thumb B checks fix IRQ mode
  and PC 1000h, varying all conditions and signed bytes. They compare
  the unconditional flag reads, including compound conditions.
- [SM83 and RP2A03](kani/branch/short_pc.rs) vary every 16-bit PC and
  signed byte on the four JR and eight status branch opcodes respectively.
  Check the required flag, target and fallthrough.
- [W65C816](../crates/w65c816/src/semantics/proofs.rs) checks all eight
  status branches given the two-byte extent. Vary every program bank,
  PC and signed byte in emulation and native M8/X8 modes. Check the
  successor, flag read and edges, including the bank crossing error.
- [SH-2](kani/branch/superh.rs) checks the public semantics of BT,
  BF, BT/S and BF/S. [SH-4](../crates/sh4/src/semantics/proofs.rs)
  checks the access and flow functions after profile validation, with
  all four PR/SZ states and all general and floating bank selections.
  Both vary every aligned PC and displacement. The slot executes
  on both /S paths. It sees the incoming SH-4 state. Its successors
  have unknown FPSCR and floating bank. Byte comparisons exercise
  SH-4 validation with the primary banks.
- [PS1 and PSP](kani/branch/mips.rs) check the BEQ and BNE codecs
  with all source fields, aligned PCs and signed displacements.
  PSP also includes BEQL and BNEL. [Delay slots](kani/branch/slot.rs)
  are a separate proof of the shared flow constructor. Vary both
  addresses, the slot point, optional link, all three execution
  policies and all three known or unknown decisions. Compare the
  reported edges and normalized slot against each feasible direction.

## risc

- [ARM946E-S](kani/risc/arm.rs) checks CLZ encoding and condition
  meaning for 15 condition fields, all NZCV values and all Rd and
  Rm other than R15. Check register identity for all pairs of
  defined modes, registers and aligned PCs in ARM and Thumb state.
  [CLZ data and flag accesses](condition-profiles.md#arm7tdmi-and-arm946e-s)
  are checked by the public comparison.
- [V810](kani/risc/v810.rs) checks encoding, PSW inputs and edges
  for every Bcond field, aligned PC and even displacement. The NOP
  checks include the zero and nonzero ignored fields.
- [VR4300 and R5900](kani/risc/mips.rs) cover all register pairs on
  BEQ, BNE, BEQL and BNEL. Check the VR4300 codecs and R5900 encoding,
  including rejection of unrepresentable targets. The public cases
  check register reads and the effect of equal operands on slot policy.
- [Gekko and 750CL](kani/risc/power.rs) check BC encoding and admission
  at every aligned PC for arbitrary targets, BO, BI, AA and LK.
  The public comparison checks CR, CTR and LR effects and edges.

## variable

- [Z80, TLCS-900/H and HuC6280](kani/variable/conditions.rs) check
  flag reads and edges at all PCs. Vary all JP conditions and 16-bit
  targets on Z80. Check the read and write of R separately from the
  one flag deciding JP. Vary every JR field, signed byte and current bank
  on TLCS-900/H. Each selector reads exactly its required bits from S, Z,
  C and P/V. The always and never selectors read none. HuC6280
  starts with T set and clears it on both edges of all eight status
  branches for every signed byte.
- [MC68000](../crates/m68000/src/semantics/proofs.rs) compares the
  condition reader with the sensitivity of all 16 decisions over all
  16 assignments of NZVC. The public comparison checks the Scc
  destination and byte write, including the constant false result.
- [V30](../crates/v30/src/semantics/proofs.rs) checks all 16 short Jcc
  conditions. Check the flag reader separately from the successor and
  control flow for a two-byte instruction. Vary CS, IP and the signed
  byte and check the end of interrupt deferral on both edges.
- [V30MZ](../crates/v30mz/src/semantics/proofs.rs) checks the profile
  filter on all 16 primary opcodes and all displacement bytes. For JLE,
  prove the representation returned by the public constructor, then
  check the public semantic API on that representation with every
  CS, IP and signed byte. Check the three flag reads and both edges.

## intel

[80386 encoding](kani/intel.rs) checks all 16 short Jcc conditions
with an operand-size override in 32-bit code, any source address
and every signed byte. The [condition reader](../crates/i386/src/semantics/proofs.rs)
is checked separately. Compute the decision over 32 assignments of
PF, SF, ZF, CF and OF and vary the bit to flip. A flag must be read
exactly when some pair of assignments that differ only in that bit
gives different decisions. The [address checks](variable.md) give
the domains for edge calculations.

## contracts

The [PS1 dispatch guard](conditions.md#ps1-dispatch) checks both
operand orders over all four register fields and all signed immediate
values. The broader [contract checks](contracts-kani.md) cover
admission, required writes and image ownership.
