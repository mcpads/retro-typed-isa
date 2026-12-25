# Image verification

[Memory rules](memory.md#image-protection) · [Final writes](../writes.md) · [Patch guide](../../guides/patching.md)

An image describes one fixed CPU profile, the placed typed instructions and
the immutable words supplied to the analysis. The consumer declares the
logical address space, placement and entry assumptions. These checks use
the existing profile facts and introduce no new instruction semantics.

## Fixed inventory

`Image::prepare` validates the entire inventory before any entry is chosen.
Each instruction must encode at its declared CPU location and occupy a
contiguous interval in logical byte space. All instruction and literal
intervals must be disjoint. A region exception must be inside its region
and disjoint from all fixed bytes. The prepared inventory can be reused
with different initial registers. Every entry starts a new graph.

## Installed bytes

`PreparedImage::check_output` compares a nonempty code inventory and every
supplied literal to one output snapshot. It includes unreachable instructions
and unused words. The caller maps each logical byte address to a file offset.
The mapping may be discontinuous. Each fixed byte must have one in-bounds
offset of its own. Compare the exact encoding in the profile's byte order
and require decoding at the original location to consume that encoding
and recover the declared instruction. Literal bytes must match in order.

Keep the intended code and words independent of the output. A different
pointer can still address permitted memory. The [write plan](../writes.md#source-resolution-and-audit)
checks the original image, ownership, writes and gaps. This comparison
checks that the output contains the inputs used by the analysis. Run both
on the same output and repeat the checks after a change. This establishes
no mapping from file offsets to runtime storage.
