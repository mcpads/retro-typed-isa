# Values across checked calls

An ordinary register analysis treats a returning call as opaque. An
opt-in region proof may carry a fact across that edge only when every
normal return of the selected body satisfies the declared relation to
the actual inputs. This applies to the word-stack conventions for
SH-2, SH-4 (each PR/SZ profile), PSX R3000A and Allegrex. Other calling
conventions need their own frame and transfer rules.

## Evidence and obligations

1. Verify a closed set of typed definitions. Keep their instructions,
   entry points, profile, contracts, internal routes, stack alignment
   and immutable words together. Reject external bodies, callbacks,
   detours and recursion. No ABI or address alone supplies evidence.
2. Add one caller with disjoint code. Check each proposed indirect
   destination against the actual value at the owner, before its slot.
   Require the exact architectural link, argument area, alignment,
   register preconditions and ready inputs after the slot.
3. At an interior return site start from the guaranteed outputs. Retain
   SP, architectural constants and explicitly preserved post-slot input
   values. Forget other volatile registers and invalidate lent stack
   bytes. Combine bypasses and backedges at their actual destinations.
4. Observe registers read by each caller instruction before it runs.
   Observe call inputs at the owner address after its slot has run.
   A later register write cannot alter an earlier stack copy. Lose
   precision on conflicting arrivals, missing origins and partial writes.
5. End at one declared boundary. Ordinary fallthrough requires balanced
   SP. Ending at a call identifies both the owner and its external
   return point. Check the invocation including the final slot, count
   the callee's stack bound, and allow live argument space. This gives
   no postcondition for the unfinished caller or its continuation.

Every reuse must account for previous stores under the expanded placement
and store policy. Each resulting graph covers all definitions, slots,
caller code and literals. Establish entry assumptions, installed bytes,
stack capacity, disjoint storage and physical aliases for that use.
Results hold on normal paths from the declared entry. They say nothing
about independent entries, termination, device state or execution frequency.

## Public API

- Construct `calls::VerifiedCallees::<S>::verify(&definitions, alignment,
  &literals, allow)`. The sealed `CallProfile` selects the frame rules.
  Use `sh2::Sh2`, a concrete `sh4::Sh4Pr*Sz*` profile with primary
  banks, `psx_r3000a::PsxR3000A` or `allegrex::Allegrex`. Keep the
  definitions' underlying slices alive. The set owns its literal data.
  A `Proof` or `Contract` alone cannot construct the set.
- Supply the caller as a `Function`. Attach `with_indirect_calls` and
  `with_local_jumps` as needed. Each pair uses CPU addresses. Unknown
  or conflicting targets fail. No mutable word policy is available.
- Use `verify_region(caller, exit, &additional_literals, allow)` for a
  typed program. New words must have fresh addresses. Store permissions
  are checked again for the entire set. A known store span overlapping
  an instruction fails even when the policy allows it. Unknown addresses
  require an independent justification. For resolved stores use
  [physical alias checks](call-obligations.md#map-all-stores) on the combined graph.
- Use `verify_installed_region` with two more arguments, the output
  bytes and the address-to-offset mapping, to require an exact match
  before receiving results. The output must include all definitions
  and both literal pools. A changed slot or a substituted body at the same
  address invalidates that use. A later image requires its own check.
- Choose `RegionExit::Fallthrough(next)` or
  `RegionExit::Call { site, resume }`. Both are external boundaries.
  A call boundary still checks the callee's requirements and normal
  returns. The caller may have entry requirements and incoming argument
  bytes, but no saves, preserved registers or return declarations there.
- Use `proof.operands(pc)` for a register read. Use
  `proof.inputs(site)` for all arguments, including the final call.
  `stack_word(0)` starts at SP after the slot. `None` means the query
  is outside the declared area or unaligned. An in-bounds argument
  without an intact data word has unknown value and no origin.
  For [common bits](registers.md#bits-shared-by-every-alternative) use
  `inputs.registers().known_bits(&reg).masked(mask)` or
  `word.bits.masked(mask)`. Stack copies keep their own facts. The
  numeric value may be a widened range even when a mask is exact.

See the [two-call example](../../crates/program-analysis/examples/checked_region_inputs.rs)
and [closed graph tests](../../crates/program-analysis/tests/verified_callees.rs).
