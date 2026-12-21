# Replacement and hook contracts

[Typed ISA protocol](../ISA.md) · [Patch guide](../guides/patching.md#inline-replacements-and-call-hooks) · [Final writes](writes.md#final-write-boundary)

## Inline replacement

`checked-replacement` is a consumer of the shared [sequence
analysis](analysis/flow.md#sequence-analysis). Its single-entry policy applies to
equal-length inline changes under one exact profile. It can be used across
profiles without extending the instruction model.

Before calling `InlineReplacement::check`, the patch generator must establish
the input revision, both instruction boundaries of the original site and the
full byte extents of retained code. A source signature that covers only a
prefix is insufficient. Retained instructions must be disjoint from the
site, including their operand bytes. Supply their analysis, independently
known entries, protected storage and the checked replacement assembly.
Check profile-specific lowering state against the selected context where
the base spans do not record it. When changing several sites, check all of
them against the original and proposed surrounding code before writing.

The caller maps each site byte and the resume point to architectural
coordinates. A second mapping identifies byte aliases such as ROM mirrors.
For every static reference the caller supplies all addressed bytes, an
empty set for a proven separate address space, or a failure when mapping
is unavailable. A file offset alone supplies none of these facts.

The check enforces the following rules.

- Both ranges must decode and re-encode exactly. Every replacement byte
  must belong to a matching placed instruction span. Instructions may
  change size within the site.
- Each instruction must have ordinary fallthrough to the supplied next
  point, including the resume context. Transfers, traps, slots and loss of
  the selected decode profile in either range fail.
- Possible writes to protected locations fail, including conditional writes,
  partial-register overlap and unknown aliasing. The consumer chooses these
  locations from its calling convention and liveness evidence.
- The ordered static reference lists must agree, including direction,
  occurrence and multiplicity. References in the replacement or retained
  code must be mapped and disjoint from the overwritten bytes.
- Every supplied entry and named incoming edge that touches the site must
  reach its exact first point. This includes return sites, resumes and
  direct trap vectors. Delayed arrivals require separate slot analysis and
  are refused. Retained indirect transfers, returns, unresolved handlers
  and profile exits also require a different policy.

The result borrows the checked bytes and exposes both sets of facts. Pass
those bytes and the same assembled source to final-write verification.
The result covers the supplied inventories only. It does not discover
additional callers, resolve symbolic memory, prove ABI or value preservation,
or permit arbitrary detours.

## Relocation and call hooks

`checked_trampoline::relocate` takes one typed instruction and two exact
points. It checks each encoding by strict decoding and compares storage
accesses and references. The caller supplies independent boundaries and
excludes entry in a slot, pending results, changes to literal data and
unreported aliases.

| Profile | Reviewed replay and payload forms | Hook linkage |
| --- | --- | --- |
| V30 | NOP, word MOV between registers, from immediate, or to or from memory, and byte register CMP with an immediate. SP operands are excluded. | Same-segment CALL and RET with stable enabled or disabled interrupt state |
| Native W65C816 | NOP, immediate LDA/LDX/LDY, INX/INY/DEX/DEY, LDA/STA with direct page, absolute, absolute X/Y or absolute long addressing at fixed M/X | JSL and RTL, including across banks |
| SH-2 | NOP, immediate or register MOV, immediate ADD and PC-relative MOV.W, MOV.L and MOVA with recomputed displacement | Paired BRA or BSR and RTS |
| PSX R3000A | LUI, ADDIU, ADDU, ORI and SLL including NOP | Paired J or JAL/JALR and JR through RA |

`Hook::check` strictly decodes the entire site. The generated body runs
the payload, replays the displaced instructions in order and returns to
the continuation in the site. Any link restoration and whole NOPs then
lead to resume. `Plan::continuation` is the index of the first site
instruction after returning. Both programs use checked assembly. Neither
window may wrap, alias the other or contain resume. Use one physical byte
key that accounts for mirrors. The [inline policy](#inline-replacement)
applies to retained entries and references across both ranges.

### Register and memory permissions

`Hook::check_with` takes explicit `Options`. Every register and flag is
assumed live at resume. Payload writes need a matched save, an unconditional
kill before any possible use in replay or an exact entry in `Hook::outputs`.
An output may change replay inputs and downstream results. `preserve`
protects a location and its aliases even when replay kills the value.
It applies to the payload. Replay retains the original writes.
Matched LIFO saves cover V30 general word registers except SP and native
W65C816 A, X and Y at their active widths. Pulls still undergo flag checks.
Peak stack depth includes the two-byte near or three-byte long call frame.

Default options grant no non-stack data accesses. For ordinary RAM,
supply separate read and write byte sets, a disjoint stack set covering
the peak, and a reference mapper that returns every addressed byte in order.
The same physical key applies to code, data and stack. A grant never
authorizes an access into either code window, the scratch stack, the
resume address, a supplied predecessor or known code starts and targets.
Stack grants must also exclude mapped references of retained instructions.
Callers still protect the full extents of retained code.
The checked body lists the resulting logical operations in `Plan::accesses`.
The consumer establishes the stack location, valid memory, comparable
input values and the absence of asynchronous or device effects.

Supply exact invariant `bindings` for each address input that needs one.
V30 uses the selected segment and any BX, BP, SI and DI operands. Native
W65C816 uses D for direct page, DBR for absolute addresses and the active
X or Y view for indexed addresses. The hook rejects invalid widths, changes
to those registers, missing inputs and offset wrap. The mapper receives
the resulting direct reference. The original ISA facts remain symbolic.

### Delayed transfers

SH-2 and PSX hooks emit an explicit NOP after each transfer. By default,
both branches leave the link register alone. `LinkMode::Clobber` requires
PR or RA as an explicit output. `SaveIn` saves the old link in an authorized
scratch register and restores it after returning. The linked body cannot
use the link or scratch. A PSX `target_register` names a separate scratch
output for LUI, ADDIU and JALR, including across jump regions. The [register
analysis](analysis/registers.md#register-analysis) must prove the exact destination.
JR through RA serves as a return only within this checked pairing.

Supply the immediate predecessor bytes in `preceding` when execution can
fall into the site. A control transfer or pending GPR load there prevents
admission. Map each static reference of this predecessor in full, including
any SH-2 literal pool bytes. Neither window may replace them. Omitting the
predecessor asserts an independent entry. The caller still owns every
incoming path and retained instruction extent.

For an existing call, including one with a retained delay slot, use
`check_delayed_call` with the typed prefix ending in the call, the expected
slot, its separately observed bytes and the expected target. It checks one
straight-line edge including the link value. `check_sh2_literal_call`
accepts MOV.L followed by JSR through the loaded register when the caller
also provides the matching pool address and immutable four-byte value.
`check_sh2_literal_jump` checks the corresponding MOV.L and JMP pair and
requires PR to remain unchanged through the slot. The reaching definition
is taken at the transfer, so the slot may reuse the target register. A jump
has no implied return site. Check any subsequent return edge separately.
The caller owns physical aliases, pool lifetime, entry coverage and image
writes. These checks do not infer callee effects or prove equivalence to
the displaced instructions.

### Verifying both writes

`Hook::prepare_writes` repeats static admission and maps each code byte to
a caller-provided file offset. Each write must map contiguously. The file
mapping is independent of runtime addresses. Supply the mapped predecessor
too when using `preceding`. `HookWrites::apply` appends both expected writes
to a layout with independently declared machine-code regions. It verifies
the original slices, typed spans, profile, reassembly and ownership against
one immutable image. `audit` checks an externally produced output against
that same layout. Both check the predecessor before and after patching.

When combining adapters, use `add_to` and route each source ID to its
matching verifier. Keep the pair together and call `check_predecessor`
on the final image. The [PSX example](../crates/checked-trampoline/examples/psx_hook.rs)
exercises address mapping, register preservation and both image checks.

For custom layouts, a project's `MachineCodeVerifier::pin_source` can
return a boxed `ProgramSource` for a contiguous checked program. The
project first binds the profile, assembly source, write ID and file range
to the independent program. The adapter verifies complete instruction
spans, decodes at their actual locations and re-encodes the result.
Declare alignment bytes and literal pools outside the program as separate
regions and include them in the same write plan.

## Comparing recorded hook runs

`Hook::compare` and `compare_with` repeat preflight and compare externally
recorded `trace::Sample` sequences. Start from matching registers and SP.
Take one observation **before** each instruction plus a final sample at
resume with empty instruction bytes. The original follows the displaced
instructions. The hooked path follows the site through the outbound slot,
the body including return and its slot, then the remaining site instructions.

Record each PC, instruction bytes, register file, flags and all active stack
bytes in ascending address order. The stack extension starts at SP on V30
or S plus one on native W65C816. It must be empty at entry and resume.
The verifier checks the return frame, saved register values, restores,
peak depth, address bindings and modeled changes. On SH-2 and PSX supply
the latched destination only during a delay slot. A pending PSX load at
any boundary is incompatible with the admitted hooks.

For non-stack memory supply `compare_recorded` with both recordings and
all logical `DataEvent` observations in execution order. Include every
byte, its architectural address, the direction and executing PC. Exclude
instruction fetches and stack traffic. Replay must agree with the original
data bytes. The verifier checks payload and replay transfers against the
observed source or destination registers or store immediate. It rejects
inconsistent repeated reads without intervening writes and checks actual
stack addresses against any supplied grant.

At resume each differing register or flag needs both an exact output
authorization and a supplied expected value. Omitted views must match the
original, including authorized but unspecified outputs. A mismatch reports
the run and sample or data event index, or the divergent resume value.
The collector owns input identity, capture integrity, comparable memory
and the absence of unrecorded activity. Matching recordings do not prove
every arithmetic result, device behavior, timing or coverage of other paths.
External emulators remain manual comparison tools outside the workspace.
