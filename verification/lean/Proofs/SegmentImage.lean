import Proofs.CallStorage

/-!
An 80386 data write can change code through a different linear view.
After applying the caller's cached descriptors, use an arbitrary partial
map from linear bytes to (space, offset). Assume an already valid image
and a permitted data write. The protected list includes instruction
bytes, including detached ones, and any additional protected data.
No access order or device behavior is inferred.

Intel 80386 Programmer's Reference Manual §§5.1, 5.2 and MOV, opcode A3.
https://www.read.seas.harvard.edu/~kohler/class/aosref/i386.pdf#page=345
-/
namespace SegmentImage
open CallStorage

abbrev Key := Nat × Nat
abbrev Memory := Key → BitVec 8

-- Give each written storage byte an unconstrained new value. Stable
-- contents must follow for every possible old image and every update.
def overlay (m : Mapping) (written : List Int) (old update : Memory) (k : Key) :=
  if some k ∈ written.map m then update k else old k

def Stable (m : Mapping) (written protectedBytes : List Int) : Prop :=
  (∀ a ∈ written ++ protectedBytes, ∃ k, m a = some k) ∧
  ∀ a ∈ protectedBytes, ∀ k, m a = some k → ∀ old update, overlay m written old update k = old k

def allowed (m : Mapping) (written protectedBytes : List Int) :=
  ((written ++ protectedBytes).map m).all Option.isSome &&
    separate m written protectedBytes

-- The converse uses an explicit 00 → FF witness at any common key.
theorem exact (m : Mapping) (written protectedBytes : List Int) :
    allowed m written protectedBytes = true ↔ Stable m written protectedBytes := by
  simp only [allowed, Bool.and_eq_true, List.all_map, List.all_eq_true,
    Function.comp_apply, Option.isSome_iff_exists, separate_iff, Stable]
  constructor
  · rintro ⟨covered,apart⟩
    refine ⟨covered, ?_⟩
    intro a ha k ka old update
    have absent : some k ∉ written.map m := by
      intro found
      obtain ⟨b,hb,kb⟩ := List.mem_map.mp found
      exact apart b hb a ha (kb.trans ka.symm)
    exact if_neg absent
  · rintro ⟨covered,stable⟩
    refine ⟨covered, ?_⟩
    intro b hb a ha same
    obtain ⟨k,ka⟩ := covered a (List.mem_append_right _ ha)
    have hit : some k ∈ written.map m := List.mem_map.mpr ⟨b,hb,same.trans ka⟩
    have changed := stable a ha k ka (fun _ => 0) (fun _ => 255)
    simp [overlay,hit] at changed

-- Translating an extent must cover every offset, including the last.
-- Use mathematical coordinates after checking the expand-up limits.
theorem lane (base off width i : Nat) :
    (base + off + i : Int) ∈ up (base + off) width ↔ i < width := by
  simp only [mem_up, StackStorage.incoming_range]
  omega

end SegmentImage
