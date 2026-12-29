# ARM shifter and arithmetic carry

[ARM predicates](arm-guard.md) · [Using the guarded policy](../reference/analysis/memory.md#predicates-on-arm-state-memory-instructions)

## Independent specification

[ARM DDI 0100I](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf)
specifies [ADC](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=154),
[RSC](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=267)
and [SBC](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=275).
ADC adds the incoming C. Subtraction consumes an extra unit for C clear.
The carry emitted by a [shift](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=444)
can become the new C of a logical operation. In particular [RRX](https://people.freebsd.org/~chuckr/arm/ARMArchitectureRefMan.pdf#page=457)
takes C into bit 31. Its shifted-out low bit cannot replace the old C
input of an enclosing ADC.

[Lean](lean/Proofs/ArmCarry.lean) uses unbounded signed and unsigned
arithmetic. It proves the narrowing and overflow rules, the complement
identity for subtraction, properties of single-bit shifts, and exact
partition of the input states by C, including failed predicates. Shifts
in the [examples](lean/AnalysisInputs/ArmCarry.lean) run one bit at a time.
The [Rust producer](../crates/program-analysis/src/memory/arm_guard/producer.rs)
instead selects the outgoing bit by index.

## Finite public comparisons

Run `verification/check.sh analysis`. The [receiver](compare/analysis/arm_carry.rs)
uses both ARM profiles for each row. The initial flags are unconstrained
or established with CMP against one using 0, 1 or the most negative signed
word. Observe all 15 conditions and the memory policies for STRCS, STRNE
and STRGE, protecting the last byte of each word separately. The ordinary
unguarded policy must always reject the corresponding write.

| Inputs | Rows |
| --- | ---: |
| ADCS, SBCS, RSCS, CMP × unshifted or RRX × CS, CC or AL × eight boundary values per operand × four initial contexts | 6,144 |
| MOVS with four shift kinds × 32 immediate fields or 256 register counts × eight input words × four initial contexts | 36,864 |

These include the zero fields for LSR #32, ASR #32 and RRX. Register
counts include high bits that must be ignored. For a zero register
count, preserve C. Rotating by 32 leaves the word unchanged and sets
C from bit 31.

## Symbolic checks

`verification/check.sh kani analysis` includes two
[harnesses](../crates/program-analysis/src/memory/arm_guard/proofs/carry.rs).
For ADC, SBC and RSC, enumerate the individual assignments in an arbitrary
incoming set. Use mathematical sums and differences widened to 64 bits
for arbitrary words, instruction conditions and the RRX choice. For MOVS,
choose an arbitrary incoming assignment, source, condition and shift.
Check NZCV against a 33-bit window. These checks concern flag effects.
They do not resolve RRX memory addresses or propagate an ADC result to
a later address register.
