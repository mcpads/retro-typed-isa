import Proofs.Branch

/-! PowerPC I-form and B-form. The two low bits encode AA and LK.
Only AA selects the base address. Both fields use signed word offsets. -/
namespace PowerBranch

variable {n p : Nat}

def word (tag : BitVec p) (f : BitVec n) (aa lk : BitVec 1) : BitVec (p + n + 2) :=
  (tag ++ f) ++ (aa ++ lk)

def target (pc : BitVec 32) (aa : BitVec 1) (f : BitVec n) :=
  Displacement.wrapped (if aa = 1 then 0 else pc) 2 f

theorem word_iff (tag : BitVec p) (f : BitVec n) (aa lk : BitVec 1)
    (w : BitVec (p + n + 2)) :
    word tag f aa lk = w ↔
      Branch.unpack tag (w.extractLsb' 2 (p+n)) = some f ∧ w.extractLsb' 0 2 = aa ++ lk := by
  rw [Branch.unpack_iff]
  constructor
  · rintro rfl
    simp [word, BitVec.extractLsb'_append_eq_left, BitVec.extractLsb'_append_eq_right]
  · rintro ⟨a,b⟩
    rw [word, ← a, ← b, BitVec.extractLsb'_append_extractLsb']

theorem target_iff (pc dest : BitVec 32) (aa : BitVec 1) (field : BitVec n)
    (hn : 0 < n) (fits : n + 2 ≤ 32) :
    target pc aa field = dest ↔
      Displacement.encode n 2 (if aa = 1 then dest.toInt else (dest - pc).toInt) =
        some field := by
  rw [target, ← Displacement.wrapped_iff _ _ hn fits]
  split <;> simp

theorem alignment (pc : BitVec 32) (aa : BitVec 1) (field : BitVec n) (hn : 0 < n)
    (aligned : pc.toNat % 4 = 0) : (target pc aa field).toNat % 4 = 0 := by
  simp only [target, Displacement.wrapped, Displacement.scaled hn, BitVec.toNat_add,
    BitVec.toNat_ofInt]
  split <;> simp <;> omega

end PowerBranch
