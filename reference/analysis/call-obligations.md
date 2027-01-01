# Stack limits, placement and tracked writes

[Call guide](../../guides/calls.md#check-a-stack-budget-and-write-sites) · [Function contracts](calls.md) · [Verification](../../verification/call-obligations.md)

These queries apply to a `calls::Proof` for PSX, Allegrex, SH-2 or SH-4.
Supply one verified definition as the root. Calls follow the static graph
including the mandatory delay slot. A structural maximum may include
a branch that no particular execution takes. A region stops at its
continuation and a detour at its declared exits.

## Account for every call

`verify_stack_limit(root, limit, budgets)` requires one additional depth
in bytes for each reachable open boundary. Supply an empty slice for a
closed root. A zero allowance still needs an explicit entry.

| Boundary | Key in `calls::limits::Boundary` | Obligation |
| --- | --- | --- |
| Assumed function | `External(target)` | Cover the entire implementation and all its descendants from the SP received at entry |
| Guarded indirect call | `Callback { caller, site, word }` | Cover every possible target of that call site, including reentry |

Repeated calls to the same external target share one allowance. Two
callback sites using the same word have different keys. Duplicate,
missing and unused keys fail, including keys for unreachable definitions.

The peak of a definition is the maximum of its local depth and each
call's suspended depth **after the slot** plus the callee peak or
allowance. Every sum must fit `u32`. The limit is inclusive. For example,
a local peak of 32 bytes, a call at depth 8 and a callee peak of 16 give
32 bytes in total. The same call at depth 24 gives 40.

`StackReport::chain` gives one attaining chain. Ties prefer a local
peak, then the lowest call address. Sum its depths and `terminal_peak`
to recover `peak`. `assumptions` lists every required budget, including
those outside that chain. The original `StackUsage::bound` remains
unavailable for an open graph.

## Check a proposed result

`StackReport::certificate()` exports a `LimitCertificate` containing one
peak per reachable definition. Supply the original proof, root, cap
and assumptions independently to `certificate.check`. The checker
reconstructs the obligations of each definition from its own outgoing
sites and the proposed child values. Each row must dominate every
alternative and be attained. The proof already excludes recursion.
External budgets, extra entries and a proposed call chain cannot be
substituted for definition rows.

## Place the stack

Use `proof.verify_stack_storage(root, limit, budgets, placement)` or
`certificate.check_storage(&proof, root, limit, budgets, placement)`.
The [placement](../../crates/program-analysis/src/calls/storage.rs)
binds an architectural SP, one inclusive allocation, stable storage
windows and additional protected ranges to the original inventory.

For entry SP `p` the reserved bytes consist of three sets.

| Set | Bytes |
| --- | --- |
| Private | `p − 1 − i` for `0 ≤ i < peak`, including suspended frames |
| Incoming arguments | `p + j` for `0 ≤ j < stack_arguments` |
| Save outputs | `p + offset + k` for each declared offset and `0 ≤ k < 4` |

Use the alignment established at verification. Each reserved byte must
fit the allocation and the 32-bit address domain. Empty ranges require
no mapping. Gaps between outputs receive no implicit grant. The byte
limit measures private depth only.

All concrete instruction bytes, literal words and tracked writable
words in the supplied function set require distinct storage identities,
including detached definitions. Each stack byte must be distinct from
all of them, every other stack byte and every extra protected byte.
Those extra protections may overlap each other and fixed objects.
Windows assign an identity by space and offset. Give aliases the same
space ID. Physical separation alone establishes no read or write access.
Include external code and additional reserved bytes as appropriate.

## Check writes during the call

For a proof obtained with `verify_*_with_words`, use its `graph` field.

- `word_writes(root)` returns one `WordWrite { entry, site, address }`
  per reachable tracked store in sorted order. A call slot belongs to
  its caller. A store in a return slot belongs to the returning function.
- `verify_word_writes(root, proposal)` checks both inclusions and rejects
  duplicates. Repeating a call does not multiply the same structural site.
- `verify_words_untouched(root, words)` requires distinct tracked words
  and forbids any store to them. A store of the old value still counts.

These checks require a closed root. An external guarantee of preservation
constrains a final value only. Neither that promise nor a stack allowance
can rule out a transient write. A reachable callback also keeps the
inventory open. Unrelated external declarations do not affect it.

The [word policy](calls.md#writable-words-and-guarded-callbacks) still
applies. In particular `Permit::Disjoint` is a caller assertion for
unresolved pointers and physical aliases. Supply accurate words, code,
literals and stack placement, check all other stores and exclude
interference. No claim covers time after an approved exit, hardware
behavior, asynchronous writers or termination.

## Map all stores

For PSX, Allegrex, SH-2 and SH-4,
[`Proof::verify_store_aliases`](../../crates/program-analysis/src/calls/aliases.rs)
requires a closed root and the same `StackPlacement` and depth limit as
the stack check. It applies that placement to each non-stack store in
the root and all reachable definitions, including slots. It accepts a
proof made with or without word tracking.

Each possible CPU byte must have a storage identity. Check it against
the complete fixed inventory, the stack reservation and additional
protections. The sole exception is a `Permit::Word` store of exactly its
own tracked word through its declared address. Additional protection
still wins. A missing bound or mapping fails. Stores may overlap other
ordinary stores. Repeated visits may contribute several ranges, and
a conservative range can include gaps between possible values.

For [SH-4 cache operations](../profiles/superh.md#sh-4), the frame
check rejects a memory selector derived from R15. Otherwise the
[word policy](../../crates/program-analysis/tests/sh4_words.rs) checks
each possible external write separately, including the displaced line
and store queue for PREF. A caller can assert `Permit::Disjoint` for
both. The [physical check](../../crates/program-analysis/tests/call_aliases.rs)
still returns `AliasError::Unresolved` when it has no bound on the
destination. No 32-byte transfer qualifies for `Permit::Word`.

`verify_words_untouched_mapped` applies this check and the tracked
no-write obligation to the same root. The original permission callback
still controls access. A writable alias cannot justify a change to a
protected byte. The result assumes correct input ranges, stable storage
identities and normal completion. See [model and cases](../../verification/call-aliases.md).
