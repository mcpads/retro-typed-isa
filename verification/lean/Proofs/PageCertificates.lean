import Proofs.PagePaths

/-! HuC6280 certificates for scalar programs with T clear. Use the
Hudson Hardware Manual §2.2 and Software Manual §§2.3, 3 and the LDA,
STA, TAMi and TMAi entries. Multiple writes follow the mask semantics
in https://github.com/pce-devel/huc/wiki/HuC6280-Instruction-Set .
TMA names a single already validated page.

The supplied graph gives the reachable instructions, all fetch bytes
and structural successors. A concrete step has one actual accumulator,
including when it updates several MPRs. A certificate gives only
independent sets *before* each instruction. There is no assumed fixed
point algorithm. External exits, device mapping and interrupts lie
outside this graph. Reserved bytes have no writable exceptions. -/
namespace PageCertificates
open PageMap PageImage

inductive Reg where
  | a | x | y | s | mpr (page : Page)
  deriving DecidableEq

def registers : List Reg := [.a,.x,.y,.s] ++ (List.finRange 8).map Reg.mpr

private theorem listed (r : Reg) : r ∈ registers := by
  cases r <;> simp [registers]

abbrev Initial := Reg → Option Bank
abbrev State := Reg → Bank
abbrev Cell := Option (List Bank)
abbrev Claim := Reg → Cell
abbrev Certificate := List Claim

def seed (initial : Initial) : Claim := fun r => (initial r).map (· :: [])

def canonical : Cell → Bool
  | none => true
  | some xs => decide (xs ≠ [] ∧ xs.Pairwise (· < ·))

-- Unknown includes every possible byte. It also records that no
-- finite proof was supplied. An explicit 256-element set cannot hide it.
def includes : Cell → Cell → Bool
  | _, none => true
  | none, some _ => false
  | some xs, some ys => xs.all ys.contains

def inside (c d : Claim) := registers.all fun r => includes (c r) (d r)

def Means (c : Cell) (v : Bank) : Prop := ∀ xs, c = some xs → v ∈ xs
def Holds (c : Claim) (σ : State) : Prop := ∀ r, Means (c r) (σ r)

theorem unknown_strict (xs : List Bank) : includes none (some xs) = false := rfl

theorem shape (xs : List Bank) :
    canonical (some xs) = true ↔ xs ≠ [] ∧ xs.Pairwise (· < ·) := by
  simp [canonical]

-- The only extra distinction beyond concrete set inclusion is the
-- explicit lack of proof. This includes the case of all 256 bytes.
theorem includes_iff (x y : Cell) :
    includes x y = true ↔ (x = none → y = none) ∧
      ∀ v, Means x v → Means y v := by
  cases x <;> cases y <;> simp [includes, Means, List.all_eq_true]

theorem inhabited {c : Claim} (ok : ∀ r, canonical (c r) = true) :
    ∃ σ, Holds c σ := by
  refine ⟨fun r => ((c r).getD []).headD 0, ?_⟩
  intro r xs eq
  have h := ok r
  change ((c r).getD []).headD 0 ∈ xs
  rw [eq] at h ⊢
  cases xs with
  | nil => simp [canonical] at h
  | cons => simp

private theorem widen {c d : Claim} {σ : State}
    (ok : inside c d = true) (member : Holds c σ) : Holds d σ := by
  intro r
  have cover := List.all_eq_true.mp ok r (listed r)
  exact ((includes_iff _ _).mp cover).2 _ (member r)

-- These operations only change A or page registers. Both branch arms
-- are structural successors. A memory load can read an arbitrary byte.
inductive Op where
  | unchanged
  | immediate (a : Bank)
  | load (address : Nat)
  | store (address : Nat) (indexed : Bool)
  | tam (mask : Bank)
  | tma (j : Page)

structure Node (n : Nat) where
  fetch : List Nat
  op : Op
  next : List (Fin n)

structure Program (n : Nat) where
  entry : Fin n
  node : Fin n → Node n
  reserved : List Nat

private def setA (σ : State) (v : Bank) : State := fun r => if r = .a then v else σ r

def execute (op : Op) (σ : State) (loaded : Bank) : State :=
  match op with
  | .immediate b => setA σ b
  | .load _ => setA σ loaded
  | .tma j => setA σ (σ (.mpr j))
  | .tam m => fun
    | .mpr j => if m.val.testBit j.val then σ .a else σ (.mpr j)
    | r => σ r
  | _ => σ

def after (op : Op) (c : Claim) : Claim := fun r =>
  match op, r with
  | .immediate a, .a => some [a]
  | .load _, .a => none
  | .tma j, .a => c (.mpr j)
  | .tam m, .mpr j => c (if m.val.testBit j.val then .a else .mpr j)
  | _, _ => c r

theorem transfer {c : Claim} {σ : State} (member : Holds c σ) (op : Op) (v : Bank) :
    Holds (after op c) (execute op σ v) := by
  intro r
  cases op <;> cases r <;> simp [after, execute, setA] <;> try exact member _
  · simp [Means]
  · simp [Means]
  · split <;> exact member _

variable {n : Nat}

inductive Reaches (g : Program n) (initial : Initial) : Fin n → State → Prop where
  | start {σ} (entry : ∀ r b, initial r = some b → σ r = b) :
      Reaches g initial g.entry σ
  | step {i j σ} (prefixPath : Reaches g initial i σ)
      (edge : j ∈ (g.node i).next) (loaded : Bank) :
      Reaches g initial j (execute (g.node i).op σ loaded)

def claim (t : Certificate) (i : Fin n) : Claim := (t[i.val]?).getD (fun _ => none)

def closed (g : Program n) (initial : Initial) (t : Certificate) :=
  decide (t.length = n) && inside (seed initial) (claim t g.entry) &&
  (List.finRange n).all fun i =>
    registers.all (fun r => canonical (claim t i r)) &&
    (g.node i).next.all fun j => inside (after (g.node i).op (claim t i)) (claim t j)

variable {g : Program n} {initial : Initial} {t : Certificate} {i : Fin n} {σ : State}

theorem closed_iff :
    closed g initial t = true ↔
      t.length = n ∧ inside (seed initial) (claim t g.entry) = true ∧
      ∀ k, (∀ r, canonical (claim t k r) = true) ∧
        ∀ j ∈ (g.node k).next, inside (after (g.node k).op (claim t k)) (claim t j) = true := by
  simp [closed, Bool.and_eq_true, List.all_eq_true, listed, and_assoc]

-- Induction is on the length of an actual path. Its final node can
-- have been visited any number of times, including the entry itself.
theorem represented (ok : closed g initial t = true) (path : Reaches g initial i σ) :
    Holds (claim t i) σ := by
  obtain ⟨_,start,edges⟩ := closed_iff.mp ok
  induction path with
  | @start σ entry =>
    apply widen start
    intro r xs hx
    obtain ⟨b,hb,rfl⟩ := Option.map_eq_some_iff.mp hx
    simp [entry r b hb]
  | step _ edge loaded ih =>
    exact widen ((edges _).2 _ edge) (transfer ih _ loaded)

theorem omitted (path : Reaches g initial i σ) (r : Reg) (xs : List Bank)
    (known : claim t i r = some xs) (absent : σ r ∉ xs) : closed g initial t = false := by
  exact Bool.eq_false_iff.mpr fun ok => absent (represented ok path r xs known)

def image (g : Program n) (initial : Initial) : Image :=
  ⟨fun j => initial (.mpr j), (List.finRange n).flatMap (fun k => (g.node k).fetch), g.reserved⟩

def inventory (img : Image) :=
  img.anchors.all (fun x => (bus img.initial x).isSome) &&
  decide ((img.code.map (bus img.initial)).Nodup)

def allKnown (c : Cell) (p : Bank → Bool) := c.any fun xs => xs.all p

theorem known_iff (c : Cell) (p : Bank → Bool) :
    allKnown c p = true ↔ c ≠ none ∧ ∀ v, Means c v → p v = true := by
  cases c <;> simp [allKnown, Means, List.all_eq_true]

private theorem each {c : Cell} {p : Bank → Bool} {v : Bank}
    (ok : allKnown c p = true) (inc : Means c v) : p v = true := by
  exact ((known_iff _ _).mp ok).2 _ inc

private def drive (x : Nat) (b : Bank) := 8192 * b.val + x % 8192

private def fetch (img : Image) (c : Claim) (x : Nat) :=
  allKnown (c (.mpr (page x))) fun b => bus img.initial x == some (drive x b)

private def data (img : Image) (p : Policy) (c : Claim) (a : Access) :=
  allKnown (c (.mpr (page a.logical))) fun b =>
    let y := some (drive a.logical b)
    allowed p a y && isolated img a y

def authorized (img : Image) (p : Policy) (node : Node n) (c : Claim) :=
  node.fetch.all (fetch img c) &&
    match node.op with
    | .load x => data img p c ⟨x,false⟩
    | .store x false => data img p c ⟨x,true⟩
    | .store x true => allKnown (c .x) fun b => data img p c ⟨(x + b.val) % 65536,true⟩
    | _ => true

def check (g : Program n) (initial : Initial) (p : Policy) (t : Certificate) :=
  let img := image g initial
  closed g initial t && inventory img &&
    (List.finRange n).all fun k => authorized img p (g.node k) (claim t k)

-- Here the bus uses the single actual page register of the concrete
-- state. Indexed and page choices need not be correlated in a claim.
def active (σ : State) (x : Nat) := wire (fun j => σ (.mpr j)) x

def accesses (op : Op) (σ : State) : List Access :=
  match op with
  | .load x => [⟨x,false⟩]
  | .store x index => [⟨(if index then (x + (σ .x).val) % 65536 else x),true⟩]
  | _ => []

def Permitted (img : Image) (p : Policy) (σ : State) (a : Access) :=
  p.logical a.write a.logical = true ∧ p.physical a.write (active σ a.logical) = true ∧
    (a.write = true → ∀ z, z ∈ img.code ∨ z ∈ img.reserved →
      z ≠ a.logical ∧ bus img.initial z ≠ some (active σ a.logical))

private theorem permitted {img : Image} {c : Claim} {a : Access} {p : Policy}
    (ok : data img p c a = true) (member : Holds c σ) : Permitted img p σ a := by
  have approved := each ok (member (.mpr (page a.logical)))
  simp only [allowed,isolated,Option.any_some,Bool.and_eq_true,
    Bool.or_eq_true,Bool.not_eq_true',List.all_eq_true, bne_iff_ne] at approved
  refine ⟨approved.1.1,approved.1.2,?_⟩
  intro store z hz
  exact (approved.2.resolve_left (by simp [store])) z (List.mem_append.mpr hz)

variable {p : Policy}

theorem obligations :
    check g initial p t = true ↔
      closed g initial t = true ∧ inventory (image g initial) = true ∧
      ∀ k, authorized (image g initial) p (g.node k) (claim t k) = true := by
  simp [check, Bool.and_eq_true, List.all_eq_true, and_assoc]

private theorem checked_data (ok : check g initial p t = true)
    (member : Holds (claim t i) σ) {a : Access}
    (ha : a ∈ accesses (g.node i).op σ) : data (image g initial) p (claim t i) a = true := by
  have both := (obligations.mp ok).2.2 i
  rw [authorized,Bool.and_eq_true] at both
  have effects := both.2
  cases hop : (g.node i).op with
  | load x =>
    simp [accesses,hop] at ha
    subst a
    rw [hop] at effects
    exact effects
  | store x ix =>
    cases ix <;> simp [accesses,hop] at ha <;> subst a <;> rw [hop] at effects
    · exact effects
    · exact each effects (member .x)
  | _ => simp [accesses,hop] at ha

-- A wide proposal must be safe for every independent combination of
-- its bytes. This can reject extra addresses even on infeasible paths.
theorem proposed_safe (ok : check g initial p t = true) (member : Holds (claim t i) σ) :
    (∀ x ∈ (g.node i).fetch, bus (image g initial).initial x = some (active σ x)) ∧
    (∀ a ∈ accesses (g.node i).op σ, Permitted (image g initial) p σ a) := by
  have both := (obligations.mp ok).2.2 i
  rw [authorized,Bool.and_eq_true] at both
  constructor
  · intro x hx
    exact beq_iff_eq.mp (each (List.all_eq_true.mp both.1 x hx) (member (.mpr (page x))))
  · exact fun _ ha => permitted (checked_data ok member ha) member

theorem path_safe (ok : check g initial p t = true) (path : Reaches g initial i σ) :
    Holds (claim t i) σ ∧
    (∀ x ∈ (g.node i).fetch, bus (image g initial).initial x = some (active σ x)) ∧
    (∀ a ∈ accesses (g.node i).op σ, Permitted (image g initial) p σ a) := by
  have member := represented (obligations.mp ok).1 path
  exact ⟨member,proposed_safe ok member⟩

theorem required_fetch (ok : check g initial p t = true) {x : Nat}
    (hx : x ∈ (g.node i).fetch) : claim t i (.mpr (page x)) ≠ none := by
  have both := (obligations.mp ok).2.2 i
  rw [authorized,Bool.and_eq_true] at both
  exact ((known_iff _ _).mp (List.all_eq_true.mp both.1 _ hx)).1

theorem required_data (ok : check g initial p t = true)
    (member : Holds (claim t i) σ) {a : Access}
    (ha : a ∈ accesses (g.node i).op σ) : claim t i (.mpr (page a.logical)) ≠ none := by
  exact ((known_iff _ _).mp (checked_data ok member ha)).1

theorem required_index (ok : check g initial p t = true) {x : Nat}
    (op : (g.node i).op = .store x true) : claim t i .x ≠ none := by
  have both := (obligations.mp ok).2.2 i
  rw [authorized,Bool.and_eq_true,op] at both
  exact ((known_iff _ _).mp both.2).1

-- The concrete transition agrees with the independent page-line model.
-- In particular a multi-page TAM writes the same byte to every selected
-- register. The TMA premise rules out zero or multiple readers.
def snapshot (σ : State) : Map := fun j => some (σ (.mpr j))

theorem tam_lines (mask loaded : Bank) :
    snapshot (execute (.tam mask) σ loaded) =
      tam (snapshot σ) mask.val (some (σ .a)) := by
  funext j
  simp only [execute, snapshot, tam]
  split <;> rfl

theorem tma_reader (mask loaded : Bank) (j : Page)
    (selected : ∀ k : Page, mask.val.testBit k.val = true ↔ k = j) :
    tma (snapshot σ) mask.val = some (some (execute (.tma j) σ loaded .a)) := by
  exact (one_reader _ _ _).mpr ⟨j,selected,by simp [snapshot,execute,setA]⟩

-- An empty set is malformed even before considering the graph. At any
-- reached point a concrete incoming value would independently forbid it.
theorem empty_cell (path : Reaches g initial i σ) (r : Reg)
    (missing : claim t i r = some []) :
    canonical (some []) = false ∧ check g initial p t = false := by
  refine ⟨by decide, Bool.eq_false_iff.mpr fun ok => ?_⟩
  have present := (path_safe ok path).1 r [] missing
  exact List.not_mem_nil present

end PageCertificates
