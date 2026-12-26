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

## Storage aliases

`PreparedImage::map_storage` takes a logical memory policy and a fixed
set of `StorageWindow` declarations. A window maps logical address `a`
to the byte at `offset + (a - logical.first())` in the named storage
space. The caller assigns the same space and offset to every view of
the same byte. Equal offsets in different spaces are independent.
The mapping must remain valid for the entire check. Use separate maps
for different bank configurations. A dynamic selector with no established
value cannot be resolved by this check.

Logical windows must be disjoint and their storage offsets must fit in
32 bits. A span can cross windows. Reject any mapping gap within the
fixed inventory, image regions, policy protections or a reachable write.
The map is used for write protection. Ordinary data reads still require
logical read permission. Projections split at window boundaries without
enumerating large regions or filling gaps between sparse operands.

Distinct fixed bytes must occupy distinct storage. A writable exception
must also be disjoint from fixed storage through every view. Apply all
logical checks first to each complete operand part. Reject a write
through another view of any instruction, literal, image region or
policy-protected byte. Region exceptions authorize only the named logical
range. They never grant access through a mirror. These rules also apply
to conditional writes and the write side of a read-modify-write operation.
