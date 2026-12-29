# Independently checked call bounds

## Contract

Give the checker the original list of locally certified routines.
The untrusted part is one pair of natural numbers per body, a proposed
additional stack peak and a rank. An empty inventory or a shape mismatch
cannot establish any bound. The checker derives all call sites, record
widths, depths, code locations and interfaces from the local proofs.

For each routine f the proposed peak must be exactly the largest of
its local peak and all costs d + r + peak(g) over calls to g, where
d is the suspended depth at that site and r is the transfer's record.
Every call must decrease rank, including a zero-cost call and any call
which does not attain the maximum. Rank only witnesses acyclicity.
Its absolute value has no architectural meaning.

A Z80 routine that saves one pair, calls a child, restores the pair,
then calls the same child again has call costs 4 + child and 2 + child.
If the child saves two pairs, the root peak is 8 bytes. Giving the
checker 6 misses the first site. Giving it 10 has no witness. If
only the second call goes to another child requiring four-byte entry
alignment, a two-byte caller guarantee is insufficient even though that
call does not set the peak.

This is a bound on the structural [call observations](nested-frames.md).
Stack placement, actual call frequency and interrupt activity are
separate questions.

## Evidence and trusted inputs

[Lean](lean/Proofs/CallCertificates.lean) relates an executable check on
a complete list of sites to the least bound on all active chains. It
assumes correct local maxima, call depths and record widths. The
[45 cases](lean/AnalysisInputs/CallCertificates.lean) give the
[Rust checker](compare/analysis/call_certificates.rs) independent peak
and rank proposals. Kani checks the edge decision and equality witness
against checked additions for symbolic depths, limits, peaks, ranks and
power-of-two alignments.

[Z80 checks](../crates/program-analysis/tests/call_certificates.rs) cover
both attaining and smaller calls. [Other profiles](../crates/program-analysis/tests/nested_frames.rs)
exercise A7 alignment, W65C816 return conventions and capacity, and the
ARM bank. Nine local changes to child cost, record, rank, alignment,
attainment, inventory length, layout, preservation or code protection
each triggered a different assertion or rejection. The checker uses the
locally certified bodies and the code disjointness check. It does not
reuse the call solver, its reverse edges or its selected chains.
