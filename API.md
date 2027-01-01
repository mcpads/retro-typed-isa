# Using the Retro Typed ISA API

Run the examples from the [workspace root](README.md#analyzing-placed-instructions). They use synthetic inputs.
Start with [one instruction](#decode-one-instruction) or [set up a Rust project](guides/setup.md).
See the [protocols](README.md#documentation) for the exact scope of each check.

## Choose a task

| Guide | Go directly to |
| --- | --- |
| <a name="use-the-crates-in-another-project"></a>[Use the crates in another project](guides/setup.md#use-the-crates-in-another-project) | <a name="local-checkout"></a>[Local checkout](guides/setup.md#local-checkout) · <a name="git-revision"></a>[Git revision](guides/setup.md#git-revision) · <a name="select-cpu-profiles-for-program-analysis"></a>[Select CPU features](guides/setup.md#select-cpu-profiles-for-program-analysis) |
| [Encode into caller storage](guides/encoding.md) | [Append to a batch](guides/encoding.md#append-to-a-batch) · [Encode without a position](guides/encoding.md#encode-without-a-position) · [Profile support](reference/encoding.md) |
| [Recheck analysis certificates](guides/certificates.md) | [One image entry](guides/certificates.md#check-one-image-entry) · [Complete coverage](guides/certificates.md#require-complete-coverage) · [Call bounds](reference/analysis/frames.md#check-a-proposed-bound) |
| [Check installed functions](guides/installed-calls.md) | [Caller and callee](guides/installed-calls.md#compare-a-caller-and-a-callee) · [Proof types and addresses](guides/installed-calls.md#choose-the-proof) · [Failure cases](guides/installed-calls.md#read-a-failure) |
| [Check MIPS slots and load delays](reference/analysis/mips-guards.md) | [PSP store](crates/program-analysis/examples/checked_allegrex_slot.rs) · [PS1 insertion](crates/program-analysis/examples/checked_psx_insertion.rs) |
| [Select an address model](guides/operand-profiles.md) | [V810 and TLCS-900/H](guides/operand-profiles.md#address-inputs) · [VR4300 and R5900](guides/operand-profiles.md#wide-registers) · [PowerPC](reference/analysis/powerpc.md) · [80386 images](reference/analysis/i386.md#protect-a-segmented-image) |
| [Check segments and page registers](guides/banked-memory.md) | [V30 and V30MZ](guides/banked-memory.md#v30-and-v30mz) · [HuC6280 after TAM](guides/banked-memory.md#huc6280) |
| [Check whole transfers](guides/banked-memory.md#v30-strings) | [V30 string graphs](guides/banked-memory.md#v30-strings) · [HuC6280 blocks and certificates](guides/banked-memory.md#blocks-and-page-certificates) |
| [Check VR4300 and R5900 calls](guides/calls.md#vr4300-and-r5900) | [Register widths and slots](reference/analysis/wide-calls.md) · [Spills and stack placement](reference/analysis/wide-calls.md#stack-and-assumptions) |
| [Check a stack budget and write sites](guides/calls.md#check-a-stack-budget-and-write-sites) | [Proposed peaks](reference/analysis/call-obligations.md#check-a-proposed-result) · [Placement](reference/analysis/call-obligations.md#place-the-stack) · [Tracked writes](reference/analysis/call-obligations.md#check-writes-during-the-call) · [Store aliases](reference/analysis/call-obligations.md#map-all-stores) |
| Track conditional addresses | [ARM IRQ example](guides/memory.md#follow-conditional-addresses) · [Flag and counter branches](reference/analysis/guarded.md) |
| Check temporary registers before inserting code | [Live registers and flags](reference/analysis/scratch.md) · [Thumb example](crates/program-analysis/examples/checked_thumb_guards.rs) |
| Choose MC68000 branch sizes | [Byte, Word and Auto](reference/assembly.md#mc68000-symbolic-branches) · [Assembler example](crates/m68000/src/assembler.rs) |
| Look up the API | <a name="choose-a-profile-type"></a>[Rust profile types](guides/setup.md#choose-a-profile-type) · <a name="find-signatures-and-run-the-examples"></a>[Rustdoc and examples](guides/setup.md#find-signatures-and-run-the-examples) |
| <a name="place-code-and-declare-inputs"></a>[Place and analyze code](guides/analysis.md#place-code-and-declare-inputs) | <a name="control-flow-and-registers"></a>[Control flow and registers](guides/analysis.md#control-flow-and-registers) · <a name="check-every-path"></a>[Check every path](guides/analysis.md#check-every-path) |
| <a name="addresses-and-bounds"></a>[Check addresses and bounds](guides/memory.md#addresses-and-bounds) | <a name="check-strided-fields"></a>[Strided fields](guides/memory.md#check-strided-fields) · <a name="check-memory-permissions"></a>[Memory permissions](guides/memory.md#check-memory-permissions) · <a name="protect-code-and-literals"></a>[Protect code and literals](guides/memory.md#protect-code-and-literals) · <a name="arm7tdmi-conditional-accesses"></a>[ARM7TDMI conditional accesses](guides/memory.md#arm7tdmi-conditional-accesses) · [ARM register lists](guides/memory.md#arm-and-thumb-register-lists) |
| [Check whole repeat instructions](reference/analysis/repeats.md) | [Graph and continuation](reference/analysis/repeats.md#whole-instructions-in-a-graph) · [Branches around transfers](reference/analysis/guarded-repeats.md) · [Storage mirrors](reference/analysis/repeats.md#storage-mirrors) · [Z80 example](crates/program-analysis/examples/checked_repeat.rs) |
| [Verify a private stack frame](guides/frames.md) | [Nested calls](guides/frames.md#bound-nested-calls) · [Stack storage](reference/analysis/frames.md#concrete-stack-storage) · [ARM and Thumb](guides/frames.md#arm-and-thumb) · [MC68000](guides/frames.md#mc68000) · [W65C816](guides/frames.md#w65c816) · [Z80](guides/frames.md#z80) |
| <a name="calls-and-stack-frames"></a>[Verify calls and stack frames](guides/calls.md#calls-and-stack-frames) | <a name="follow-a-register-through-a-call"></a>[Track a register through a call](guides/calls.md#follow-a-register-through-a-call) · [SM83 restart frame](guides/calls.md#check-an-sm83-restart-frame) · <a name="required-writes-and-byte-routes"></a>[Required writes and byte routes](guides/calls.md#required-writes-and-byte-routes) |
| <a name="sm83-buffer-checks"></a>[Check SM83 buffers](guides/sm83.md#sm83-buffer-checks) | <a name="padded-prefixes-and-byte-mappings"></a>[Padded prefixes and byte mappings](guides/sm83.md#padded-prefixes-and-byte-mappings) · <a name="sm83-word-checks"></a>[Word checks](guides/sm83.md#sm83-word-checks) · [Register allocation](guides/sm83.md#choose-a-different-allocation) · <a name="counted-stores-through-de"></a>[Counted stores through DE](guides/sm83.md#counted-stores-through-de) |
| <a name="object-fields-and-superh-routes"></a>[Check object fields and SuperH routes](guides/fields.md#object-fields-and-superh-routes) | <a name="compare-two-superh-loads"></a>[Compare two loads](guides/fields.md#compare-two-superh-loads) · <a name="sh-4-call-setup"></a>[SH-4 call setup](guides/fields.md#sh-4-call-setup) · <a name="sh-4-constant-fields"></a>[SH-4 constant fields](guides/fields.md#sh-4-constant-fields) · <a name="sh-2-longword-choices-and-word-stores"></a>[SH-2 longword choices and word stores](guides/fields.md#sh-2-longword-choices-and-word-stores) |
| <a name="callbacks-and-jump-tables"></a>[Check dispatch and callbacks](guides/dispatch.md#callbacks-and-jump-tables) | [Dispatch into functions](guides/dispatch.md#dispatch-into-functions) · [PSX paths](guides/dispatch.md#psx-jump-tables) · [MC68000 tables](guides/dispatch.md#mc68000-indexed-longwords) · [Z80 byte routes](guides/dispatch.md#z80-byte-routes) |
| <a name="checking-a-patch-before-writing"></a>[Verify a patch before writing](guides/patching.md#checking-a-patch-before-writing) | <a name="inline-replacements-and-call-hooks"></a>[Inline replacements and call hooks](guides/patching.md#inline-replacements-and-call-hooks) · [Final-write contract](reference/writes.md#final-write-boundary) |
| [Verify an installed image](guides/image.md) | [Compare installed bytes](guides/image.md#compare-the-installed-bytes) · [Storage aliases](guides/image.md#check-storage-aliases) · [Independent entries](guides/image.md#check-independent-entries) · [Complete coverage](guides/image.md#require-complete-coverage) |

## Decode one instruction

The [first example](crates/sm83/examples/placed_instruction.rs) decodes a
conditional branch at CPU address `0x0200`, encodes it again and checks
both destinations.

```sh
cargo run --locked -p sm83 --example placed_instruction
```

It prints `Taken 0x0204, fallthrough 0x0202`.

Import `TypedIsa` and `StaticSemantics` from `typed_isa_core` to use the
shared methods on a profile such as `sm83::Sm83`.

| Call | What to keep |
| --- | --- |
| `Sm83::decode_with_semantics(&window, &pc)?` | The decoded instruction and its [static facts at the original address](ISA.md#analyze-source-bytes). |
| `Sm83::decode_one(&window, &pc)?` | The typed instruction and the exact prefix it consumed. A slice may contain more instructions. |
| `Sm83::encode_one(decoded.instruction(), &pc)?` | The encoded bytes. At the original location compare these with `decoded.source()`. |
| `Sm83::semantics(decoded.instruction(), &pc)?` | The control action, fallthrough, delay slot, location accesses and static references. |

In this example the next byte after the branch belongs to a NOP. Comparing
the encoded branch with the whole input window would reject a valid decode.
The two destinations describe possible control flow. Choosing one requires
a fact about the zero flag.
