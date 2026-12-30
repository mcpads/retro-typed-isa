/-!
A straight-line instruction preserving the control flags must transport
each possible assignment, including combinations with no preceding CMP.
Generate the choices by independently deciding whether each field is set.
The 16-bit query retains a low key when either parity is possible.
-/
namespace GuardDomains

inductive Domain where
  | integer | t | zc | four | five
  deriving DecidableEq

def weights : Domain → List Nat
  | .integer => []
  | .t => [1]
  | .zc => [4,2]
  | .four => [8,4,2,1]
  | .five => [16,8,4,2,1]

def settings : List Nat → List Nat
  | [] => [0]
  | w::ws =>
    let low := settings ws
    low ++ low.map (· + w)

def keys (d : Domain) := settings (weights d)

def mask (xs : List Nat) := (xs.map (fun i => 2^i)).sum

theorem fits (d : Domain) :
    (keys d).Nodup ∧ (keys d).length = 2^(weights d).length ∧
    (keys d).all (· < 32) = true ∧ mask (keys d) < 2^32 := by
  cases d <;> decide

-- The successor relation is identity on control fields. A proposed
-- set is complete exactly when it covers the image of every entry.
def covers (d : Domain) (offer : List Nat) : Bool :=
  (keys d).all fun n => offer.contains n

theorem closure (d : Domain) (offer : List Nat) :
    covers d offer = true ↔ ∀ n ∈ keys d, n ∈ offer := by
  simp [covers]

theorem omission (d : Domain) :
    covers d (keys d) = true ∧ covers d (keys d).dropLast = false := by
  cases d <;> decide

def projected (xs : List Nat) := (xs.map (· % 16)).eraseDups

theorem projection (xs : List Nat) (bound : ∀ n ∈ xs, n < 32)
    (i : Nat) (hi : i < 16) :
    i ∈ projected xs ↔ i ∈ xs ∨ i+16 ∈ xs := by
  simp only [projected, List.mem_eraseDups, List.mem_map]
  constructor
  · rintro ⟨n, h, eq⟩
    have := bound n h
    rcases (show n = i ∨ n = i+16 by omega) with rfl | rfl
    · exact Or.inl h
    · exact Or.inr h
  · rintro (h|h)
    · exact ⟨i,h,by omega⟩
    · exact ⟨i+16,h,by omega⟩

end GuardDomains
