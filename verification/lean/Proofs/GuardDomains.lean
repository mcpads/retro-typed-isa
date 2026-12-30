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

-- A caller can name C alone on TLCS-900/H, the four individual bits
-- of CR0 or the V810 PSW, or all five arithmetic flags on Intel and NEC.
inductive Inputs where
  | carry | four | five

def domain : Inputs → Domain
  | .five => .five
  | _ => .four

def exposed : Inputs → List Nat
  | .carry => [2]
  | .four => [8,4,2,1]
  | .five => [16,8,4,2,1]

-- Each pair gives the weight of a field and its required value.
abbrev Bindings := List (Nat × Nat)

def examples (g : Inputs) : List Bindings :=
  ((exposed g).flatMap fun w => [[(w,0)],[(w,1)]]) ++
  match g with
  | .carry => []
  | .four => [[(8,0),(1,1)],[(8,1),(1,0)]]
  | .five => [[(16,0),(1,1)],[(16,1),(1,0)]]

-- Construct the possible sums using only the free fields. Pinned ones
-- contribute a fixed offset. No state from the worklist is an input.
def constrained (g : Inputs) (bs : Bindings) : List Nat :=
  let free := (weights (domain g)).filter fun w => !(bs.any (·.1 == w))
  let offset := (bs.map fun (w,v) => w*v).sum
  (settings free).map (· + offset)

def field (k w : Nat) := (k / w) % 2

-- Independently filter the unconstrained assignments by reading their
-- individual fields. The two descriptions must select exactly the same
-- rows, with a witness lost when the last successor is removed.
theorem constraints (g : Inputs) :
    ((examples g).all fun bs =>
      let required := (keys (domain g)).filter fun k =>
        bs.all fun (w,v) => field k w == v
      let proposed := constrained g bs
      proposed == required &&
        proposed.length == 2^((weights (domain g)).length - bs.length) &&
        !(required.all proposed.dropLast.contains)) = true := by
  cases g <;> decide

end GuardDomains
