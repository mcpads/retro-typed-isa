# ARM memory predicates

[Usage](../guides/memory.md#arm7tdmi-conditional-accesses) · [Scope](../reference/analysis/memory.md#predicates-on-arm-state-memory-instructions)

The [ARM7TDMI-S instruction set](https://iitd-plos.github.io/col718/ref/arm-instructionset.pdf#page=5)
gives the 15 conditions in table 4-2 and data processing in §4.5.
[ARM DDI 0100I A3.2](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=111)
defines a failed predicate as having no data effect.
[CMN](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=176)
and [CMP](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=178)
distinguish unsigned carry and no-borrow. Logical operations take the
shifter carry from addressing mode 1 in A5.1.

## Coverage of the mathematical model

[ArmGuard](lean/Proofs/ArmGuard.lean) builds flags from mathematical
integer operations. The ten equality and order conditions after CMP
agree with signed and unsigned integer comparisons. Addition uses a
widened unsigned sum and signed overflow. The decision to skip requires
a nonempty set of incoming assignments, all failing the condition.

The [worklist](lean/Proofs/Worklist.lean) starts with every NZCV
assignment at entry and joins by set union. Each strict increase adds
at least one of 16 assignments. The model admits a completed run on
every finite graph. After any completed run, every taken memory
instruction on a represented finite path still requires checking. This
assumes the supplied edges and producer effects cover the path. The
Rust graph, decoder and producer implementations need separate checks.

## Public API comparisons

Run `verification/check.sh analysis`. The [generator](lean/AnalysisInputs/ArmGuard.lean)
and [receiver](compare/analysis/arm_guard.rs) use the same declared
domains. The receiver decodes literal ARM words independently for
each profile and checks both the ordinary policy and the guarded policy.
The store writes four bytes starting at `0x02000004`. Only the last byte
is protected. Unknown execution must retain the protection error.

| Tag | Cases | Inputs |
| --- | ---: | --- |
| `armGuard` | 12,480 | 13 flag producers with unshifted Rm, eight values on each side of the operation, all 15 store conditions |
| `armConditional` | 900 | CMP against zero on four values, all 15 producer conditions crossed with all 15 store conditions |
| `armUnknown` | 15 | CMP of unknown registers followed by each store condition |

The [carry and shift checks](arm-carry.md) add 43,008 rows for both
profiles and two Kani harnesses. Their three stores use separate policies.

The [regressions](../crates/program-analysis/tests/arm_guard.rs) also
cover entry and loop arrivals, joins, status banks, shifts, opaque
calls, a doubleword transfer, a strided address set and SWP.

## Symbolic Rust checks

Run `verification/check.sh kani analysis`. The [harnesses](../crates/program-analysis/src/memory/arm_guard/proofs.rs)
exercise the production flag transfer and decision to check memory.
The graph and policy traversal are covered by the public API comparisons.

| Harness | Oracle and domain |
| --- | --- |
| `guard_consensus` | Evaluate the condition on each represented concrete state for all 15 conditions and all subsets of the 16 assignments, including the empty set. |
| `cmp_store` | Compare arbitrary u32 operands using signed and unsigned integer order and a widened difference. Check all 15 conditions. |
| `arithmetic_flags` | Check SUBS, RSBS, ADDS and CMN on arbitrary u32 inputs, old flags and predicates using a 33-bit biased difference or sum and a signed 64-bit result. |
| `conditional_clobber` | Every possible input, output, clobber mask and predicate. A skipped producer must preserve the input. |
| `tst_immediate` | Every 32-bit source, encoded immediate, even rotation, input flag assignment and condition. Obtain the shifter result from a duplicated 32-bit word. |
