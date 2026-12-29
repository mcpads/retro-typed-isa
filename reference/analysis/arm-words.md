# ARM and Thumb register-list words

[Memory rules](memory.md#arm7tdmi-access-when-executed) · [Caller example](../../crates/program-analysis/examples/checked_arm_words.rs) · [Frame contracts](frames.md#arm7tdmi-and-arm946e-s)

Use `memory::arm7` or `memory::arm946`. Call `arm_block` or `thumb_block`
with the placed instruction, analysis point and incoming physical register
values. An invalid placement, mode or instruction gives an error. A valid
instruction without a register list gives `Ok(None)`. At a graph index
use `arm7_block` or `arm946_block`. A missing index also gives `None`.

A [block](../../crates/program-analysis/src/memory/arm/words.rs) keeps the
aggregate `operand`. Read its `source.kind` and `source.occurrence` along
with `condition`. On the executed path a memory write takes each register
as a source, and a memory read uses it as a destination. A PC entry alone
does not determine the value stored, the branch target or a valid return.

Each selected register occupies four bytes in ascending register order.
For base B and list size N, addresses increase by four from the first
word below. Write-back uses the incoming bank.

| Mode | Lowest address | Updated base when requested |
| --- | --- | --- |
| IA, Thumb POP and Thumb multiples | B | B + 4N |
| IB | B + 4 | B + 4N |
| DA | B − 4N + 4 | B − 4N |
| DB and Thumb PUSH | B − 4N | B − 4N |

* A Thumb LDMIA that loads its base keeps the loaded value. In that
  case and with no write-back, `write_back` is `None`. Check the word
  destinations separately for a load into the base.
* A failed aggregate transfer preserves the register list and propagates
  the error to every word and requested update. The checked address
  update may overflow even if all accessed bytes fit.
* User-bank forms read the base in the incoming mode. LDM with S and PC
  loads the incoming bank before restoring status. Unknown banked
  registers remain explicit. The [profile limits](../profiles/arm.md#arm7tdmi)
  still apply.

For IRQ SP `0x03007f00`, both `STMDB sp!,{r4,lr}` and `STMDB sp!,{r4,r5}`
write `0x03007ef8..=0x03007eff`. Only the first saves IRQ LR at
`0x03007efc`. The [frame checker](frames.md#arm7tdmi-and-arm946e-s)
uses the same offsets to trace entry values across supported stack
operations and verify an ordinary return. It requires a declared caller
state, a private stack and a valid incoming link.

See [ARM DDI 0100I](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a)
A2.4, A4.1.20–22, A4.1.97–98, A5.4 and A7.1.27, .49–50, .57.
The [Lean model](../../verification/lean/Proofs/ArmWords.lean) proves
byte ownership and saved-link slot correspondence. The
[comparison](../../verification/compare/effects/arm_words.rs) checks both
profiles through their public APIs for the [listed inputs](../../verification/lean/EffectInputs/ArmWords.lean).
[Kani](../../crates/program-analysis/src/memory/arm/words/proofs.rs)
checks the offset iterator for all masks and the checked base update
for all four address modes. The conditional IRQ proof takes an eight-byte
aggregate as given and varies the incoming address and its availability.
