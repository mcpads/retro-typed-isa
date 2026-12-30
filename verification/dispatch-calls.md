# Comparing table dispatch and calls

[Contract suite](contracts.md) · [Kani bounds](contracts-kani.md) · [Public examples](../guides/dispatch.md#dispatch-into-functions)

The input listings name the instructions, table bytes and expected
destinations independently. The Rust receivers submit actual typed bodies
to the public checks. The comparisons cover 600 rows. A rejected proposal
is checked against its own expected result. The Lean theorems concern the
stated instruction templates and assumptions. They do not verify the Rust
decoder, arbitrary functions or the installation of any particular image.

## MC68000

[Motorola M68000PRM §§2.2.7 and 4](https://www.nxp.com.cn/docs/en/reference-manual/M68000PRM.pdf)
define indexed addresses, longword data, branching and returns. The
[model](lean/Proofs/M68kDispatch.lean) reconstructs each big-endian long,
retains logical target identity and projects bytes onto the 24-bit bus
for placement. It checks ranked call edges, stack balance, preservation
and the maximum simultaneous depth, including a BSR's own record.

The [75 selection and 126 mapping rows](lean/ContractInputs/M68kDispatch.lean)
vary lookup fields, bytes, expected addresses, bodies, reservations,
privilege and mirrors. The [receiver](compare/contracts/m68k_dispatch.rs)
checks 97 admissions and 104 refusals. The incoming selector range,
return record, map and immutability remain assumptions.

## PS1

[IDT R30xx Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=241)
defines JAL, its link address and slot. The [model](lean/Proofs/PsxCallPaths.lean)
compares registers on paths through a saved RA, a direct call, a load
delay and the return slot. It checks the save against the bytes lent to
the child. Entry arguments use the state after the relevant slot.

The [receiver](compare/contracts/psx_call_paths.rs) checks 44 graph and
demand rows plus 35 [contract variations](lean/ContractInputs/PsxCallPaths.lean)
with 8 admissions. The [Rust tests](../crates/program-analysis/tests/psx_dispatch_calls.rs)
also use a function as both a root and a callee. The visible register may
be needed by the outside caller even if every internal continuation kills
it. Register demand can conservatively include other continuations.

## SuperH

The [SH-2](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=190)
and [SH-4](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=271)
prefixes use the pre-slot jump register and post-slot arguments.
[The model](lean/Proofs/SuperHDispatch.lean) reconstructs bytes in each
profile's order, quantifies over the supplied selector domain and checks
the nested PR save and restore in the example. It assumes a private
stack and identity storage. Separate [Rust tests](../crates/program-analysis/tests/superh_dispatch_calls.rs)
exercise non-identity maps.

The [input set](lean/ContractInputs/SuperHDispatch.lean) has 64 cases
for SH-2 and each of four SH-4 PR/SZ modes. The
[receiver](compare/contracts/superh_dispatch.rs) checks 130 admissions and
190 refusals. The caller establishes R0's range, the base register, mode
and installed table. The integer sample does not establish FPU behavior.
