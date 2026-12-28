import Proofs.Image

/-! Paired installation under fixed file coordinates. Byte identities
come from an independently pinned site and body. Extra writes are explicit
and the predecessor must hold in both snapshots. -/
namespace HookImage
open Image

def matchesAt (image : List Nat) (ps : Claims) :=
  ∀ p ∈ ps, image[p.1]? = some p.2

def keys (ps : Claims) := ps.map Prod.fst

def accepted (baseline image : List Nat) (site body extra prior : Claims) :=
  matchesAt baseline prior ∧ matchesAt image prior ∧
  Audit baseline baseline.length (site ++ body ++ extra) image

theorem exactly (baseline image : List Nat) (site body extra prior : Claims)
    (checked : matchesAt baseline prior) (fits : admitted baseline baseline.length (site ++ body ++ extra)) :
    accepted baseline image site body extra prior ↔
      image = build baseline baseline.length (site ++ body ++ extra) ∧ matchesAt image prior := by
  constructor
  · rintro ⟨_,pre,audit⟩
    exact ⟨unique_image audit (built_passes 0 fits),pre⟩
  · rintro ⟨rfl,pre⟩
    exact ⟨checked,pre,built_passes 0 fits⟩

theorem both {baseline image : List Nat} {site body extra prior : Claims}
    (ok : accepted baseline image site body extra prior) :
    matchesAt image site ∧ matchesAt image body ∧ matchesAt image extra ∧
    ∀ i, i < baseline.length → i ∉ keys site → i ∉ keys body → i ∉ keys extra →
      image[i]? = baseline[i]? := by
  obtain ⟨_,_,_,installed,outside⟩ := ok
  refine ⟨fun p h => installed p (by simp [h]), fun p h => installed p (by simp [h]),
    fun p h => installed p (by simp [h]), ?_⟩
  intro i hi s b e
  apply outside _ hi
  simp [keys] at s b e
  simp [s,b,e]

-- An independently authorized write cannot change a guarded byte.
theorem conflict {base out : List Nat} {s b e p : Claims} {i x y : Nat}
    (prior : (i,x) ∈ p) (extra : (i,y) ∈ e) (diff : x ≠ y) :
    ¬accepted base out s b e p := by
  intro ok
  have hx := ok.2.1 _ prior
  have hy := (both ok).2.2.1 _ extra
  exact diff (Option.some.inj (hx.symm.trans hy))

-- Pointwise coverage of a contiguous mapping includes the very last
-- file byte. For half-open intervals the endpoint itself must fit too.
def mapped (limit offset length : Nat) (locate : Nat → Option Nat) :=
  offset + length ≤ limit ∧ ∀ i, i < length → locate i = some (offset+i)

theorem injective {limit start count : Nat} {locate : Nat → Option Nat}
    (ok : mapped limit start count locate) {i j} (hi : i < count) (hj : j < count) :
    locate i = locate j ↔ i = j := by
  rw [ok.2 _ hi, ok.2 _ hj]
  simp

theorem disjoint (a b m n : Nat) (hm : 0 < m) (hn : 0 < n) :
    (a+m ≤ b ∨ b+n ≤ a) ↔
      ¬∃ i, a ≤ i ∧ i < a+m ∧ b ≤ i ∧ i < b+n := by
  constructor
  · rintro h ⟨i,bounds⟩
    omega
  · intro h
    by_cases order : a ≤ b
    · exact .inl (Nat.le_of_not_lt fun lt => h ⟨b,order,lt,by omega,by omega⟩)
    · exact .inr (Nat.le_of_not_lt fun lt => h ⟨a,by omega,by omega,by omega,lt⟩)

end HookImage
