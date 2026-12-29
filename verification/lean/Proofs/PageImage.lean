import Proofs.PageMap

/-! HuC6280 Hardware Manual §2.2. A TAM changes only the selected page
registers. Fetch and ordinary data transfers use the resulting lines.
Protection is an additional image contract: instruction and reserved
bytes retain their entry identities even if their mappings later change.

A site lists the logical bytes of one placed instruction or region with
a common set of incoming maps. The operands are concrete logical bytes.
Control edges, logical addresses and publication of the initial image
are supplied. No inference about RAM, devices or interruptions is used. -/
namespace PageImage
open PageMap

structure Image where
  initial : Map
  code : List Nat
  reserved : List Nat

def Image.anchors (i : Image) := i.code ++ i.reserved

structure Access where
  logical : Nat
  write : Bool

structure Site where
  fetch : List Nat
  maps : List Map
  data : List Access

structure Policy where
  logical : Bool → Nat → Bool
  physical : Bool → Nat → Bool

-- Each lookup uses only one coordinate of an incoming map. The join
-- forgets cross-page correlation while retaining unknown alternatives.
def join (ms : List Map) (i : Page) := (ms.map fun m => m i).eraseDups

def choices (ms : List Map) (x : Nat) :=
  (join ms (page x)).map fun c => c.map fun b => 8192 * b.val + x % 8192

theorem choice_iff (ms : List Map) (x : Nat) (v : Option Nat) :
    v ∈ choices ms x ↔ ∃ m ∈ ms, bus m x = v := by
  simp [choices,join,List.mem_map,List.mem_eraseDups,bus,Nat.mul_comm]
  grind

theorem absence (ms : List Map) (x : Nat) :
    none ∈ choices ms x ↔ ∃ m ∈ ms, m (page x) = none := by
  simp [choice_iff,bus]

def addresses (ms : List Map) (x : Nat) :=
  ((choices ms x).filterMap id).eraseDups.mergeSort

theorem address_iff (ms : List Map) (x b : Nat) :
    b ∈ addresses ms x ↔ ∃ m ∈ ms, bus m x = some b := by
  simp [addresses, List.mem_eraseDups, List.mem_mergeSort, List.mem_filterMap, choice_iff]

private theorem all_choices (ms : List Map) (x : Nat) (p : Option Nat → Bool) :
    (choices ms x).all p = true ↔ ∀ m ∈ ms, p (bus m x) = true := by
  rw [List.all_eq_true]
  constructor
  · exact fun h m hm => h _ ((choice_iff ..).mpr ⟨m,hm,rfl⟩)
  · intro h v hv
    obtain ⟨m,hm,rfl⟩ := (choice_iff ..).mp hv
    exact h m hm

def fetches (i : Image) (ss : List Site) :=
  ss.all fun s => s.fetch.all fun x =>
    (choices s.maps x).all fun b => i.code.contains x && b.isSome && bus i.initial x == b

def operands (ss : List Site) (p : Access → Option Nat → Bool) :=
  ss.all fun s => s.data.all fun a => (choices s.maps a.logical).all (p a)

def allowed (p : Policy) (a : Access) (b : Option Nat) :=
  p.logical a.write a.logical && b.any (p.physical a.write)

def isolated (i : Image) (a : Access) (b : Option Nat) :=
  !a.write || i.anchors.all fun z => z != a.logical && bus i.initial z != b

inductive Verdict where
  | ok | missingAnchor | changedFetch | missingData | alias | denied
  deriving DecidableEq

-- The diagnostic precedence here is for the fixture generator. Its
-- comparisons isolate individual causes of failure.
def check (i : Image) (p : Policy) (ss : List Site) : Verdict :=
  if !i.anchors.all (fun z => (bus i.initial z).isSome) then .missingAnchor
  else if !fetches i ss then .changedFetch
  else if !operands ss (fun _ b => b.isSome) then .missingData
  else if !operands ss (isolated i) then .alias
  else if !operands ss (allowed p) then .denied
  else .ok

-- The reference obligation is per incoming path, without any join.
def Stable (i : Image) (m : Map) (x : Nat) :=
  x ∈ i.code ∧ ∃ y, bus m x = some y ∧ bus i.initial x = some y

def Granted (i : Image) (p : Policy) (m : Map) (a : Access) :=
  ∃ y, bus m a.logical = some y ∧ p.logical a.write a.logical = true ∧
    p.physical a.write y = true ∧
    (a.write = true → ∀ z, z ∈ i.code ∨ z ∈ i.reserved →
      z ≠ a.logical ∧ bus i.initial z ≠ some y)

private theorem fetches_iff (i : Image) (ss : List Site) :
    fetches i ss = true ↔
      ∀ s ∈ ss, ∀ x ∈ s.fetch, ∀ m ∈ s.maps, Stable i m x := by
  unfold fetches
  rw [List.all_eq_true]
  apply forall_congr'; intro s
  apply forall_congr'; intro hs
  rw [List.all_eq_true]
  apply forall_congr'; intro x
  apply forall_congr'; intro hx
  rw [all_choices]
  simp only [Bool.and_eq_true,List.contains_iff_mem,
    Option.isSome_iff_exists,beq_iff_eq,Stable]
  constructor
  · intro h m hm
    obtain ⟨⟨mem,y,eq⟩,atEntry⟩ := h m hm
    exact ⟨mem,y,eq,atEntry.trans eq⟩
  · intro h m hm
    obtain ⟨mem,y,eq,atEntry⟩ := h m hm
    exact ⟨⟨mem,y,eq⟩,atEntry.trans eq.symm⟩

private theorem operands_iff (ss : List Site) (p : Access → Option Nat → Bool) :
    operands ss p = true ↔
      ∀ s ∈ ss, ∀ a ∈ s.data, ∀ m ∈ s.maps, p a (bus m a.logical) = true := by
  unfold operands
  rw [List.all_eq_true]
  apply forall_congr'; intro s
  apply forall_congr'; intro hs
  rw [List.all_eq_true]
  apply forall_congr'; intro a
  apply forall_congr'; intro ha
  exact all_choices s.maps a.logical (p a)

private theorem admitted (i : Image) (p : Policy) (ss : List Site) :
    check i p ss = .ok ↔
      i.anchors.all (fun z => (bus i.initial z).isSome) = true ∧
      fetches i ss = true ∧ operands ss (fun _ b => b.isSome) = true ∧
      operands ss (isolated i) = true ∧ operands ss (allowed p) = true := by
  unfold check
  grind

theorem sound_and_complete (i : Image) (p : Policy) (ss : List Site) :
    check i p ss = .ok ↔
      (∀ x, x ∈ i.code ∨ x ∈ i.reserved → ∃ y, bus i.initial x = some y) ∧
      ∀ s ∈ ss, ∀ m ∈ s.maps,
        (∀ x ∈ s.fetch, Stable i m x) ∧ (∀ a ∈ s.data, Granted i p m a) := by
  rw [admitted, fetches_iff, operands_iff, operands_iff, operands_iff, List.all_eq_true]
  simp only [Option.isSome_iff_exists,Image.anchors,List.mem_append]
  constructor
  · rintro ⟨known,fetch,data,sep,grant⟩
    refine ⟨known,fun s hs m hm => ⟨fun x hx => fetch s hs x hx m hm,?_⟩⟩
    intro a ha
    obtain ⟨y,eq⟩ := data s hs a ha m hm
    have permit := grant s hs a ha m hm
    have safe := sep s hs a ha m hm
    simp [isolated,allowed,eq] at permit safe
    refine ⟨y,eq,permit.1,permit.2,?_⟩
    intro write
    simpa [write,Image.anchors,List.mem_append] using safe
  · rintro ⟨known,h⟩
    refine ⟨known,fun s hs x hx m hm => (h s hs m hm).1 x hx,?_,?_,?_⟩ <;>
      intro s hs a ha m hm <;>
      obtain ⟨y,eq,logical,physical,disjoint⟩ := (h s hs m hm).2 a ha
    · exact ⟨y,eq⟩
    · by_cases isWrite : a.write
      · simp [isolated,isWrite,eq]
        simpa only [Image.anchors,List.mem_append] using disjoint isWrite
      · simp [isolated,isWrite]
    · simp [allowed,logical,eq,physical]

-- A shared suffix, including its instruction fetches, succeeds at a
-- branch join exactly when each predecessor can use it separately.
def resume (front : List Site) (fetch : List Nat) (ms : List Map) (data : List Access) :=
  front ++ [Site.mk fetch ms data]

theorem suffix_iff (i : Image) (p : Policy) (front : List Site) (fetch : List Nat)
    (ms : List Map) (data : List Access) :
    check i p (resume front fetch ms data) = .ok ↔
      check i p front = .ok ∧ ∀ m ∈ ms,
        (∀ x ∈ fetch, Stable i m x) ∧ (∀ a ∈ data, Granted i p m a) := by
  simp only [sound_and_complete,resume,List.forall_mem_append,List.forall_mem_cons]
  grind

theorem branch (i : Image) (p : Policy) (front : List Site) (fetch : List Nat)
    (left right : Map) (data : List Access) :
    check i p (resume front fetch [left,right] data) = .ok ↔
    check i p (resume front fetch [left] data) = .ok ∧
    check i p (resume front fetch [right] data) = .ok := by
  simp only [suffix_iff,List.forall_mem_cons]
  grind

-- If the next opcode and its operand straddle a page boundary the
-- condition applies to each of the pages independently.
theorem after_tam (i : Image) (mask : Nat) (a : Option Bank) (x : Nat)
    (declared : x ∈ i.code) {b : Bank} (initial : i.initial (page x) = some b) :
    Stable i (tam i.initial mask a) x ↔
      (mask.testBit (page x).val = true → a = some b) := by
  simp only [Stable,declared,true_and,tam,bus,initial,Option.map_some]
  cases a <;> split <;> simp_all <;> grind

-- Even one selected byte changed along one incoming edge invalidates
-- the suffix. Neither its position in the instruction nor the order
-- of incoming edges matters.
theorem changed_byte (i : Image) (p : Policy) (front : List Site) (fetch : List Nat)
    (ms : List Map) (data : List Access) {mask : Nat} {a : Option Bank}
    (edge : tam i.initial mask a ∈ ms) {x : Nat} (used : x ∈ fetch)
    {b : Bank} (initial : i.initial (page x) = some b)
    (selected : mask.testBit (page x).val = true) (different : a ≠ some b) :
    check i p (resume front fetch ms data) ≠ .ok := by
  intro h
  have stable := (((suffix_iff ..).mp h).2 _ edge).1 _ used
  exact different ((after_tam i mask a x stable.1 initial).mp stable selected)

theorem protected_write (i : Image) (p : Policy) (ss : List Site) {s : Site}
    (site : s ∈ ss) {m : Map} (atSite : m ∈ s.maps)
    {x : Nat} (store : ⟨x,true⟩ ∈ s.data) {z : Nat} (anchor : z ∈ i.code ∨ z ∈ i.reserved)
    {b : Nat} (active : bus m x = some b) (fixed : bus i.initial z = some b) :
    check i p ss ≠ .ok := by
  intro h
  obtain ⟨y,eq,_,_,separate⟩ := ((sound_and_complete ..).mp h).2 _ site _ atSite |>.2 _ store
  cases eq.symm.trans active
  exact (separate rfl z anchor).2 fixed

-- The protection target is still the original byte if the same TAM
-- also remaps the page containing the protected logical address.
theorem tam_alias (i : Image) (p : Policy) (ss : List Site) {s : Site}
    (site : s ∈ ss) {mask : Nat} {b : Bank}
    (edge : tam i.initial mask (some b) ∈ s.maps) {x z : Nat}
    (store : ⟨x,true⟩ ∈ s.data) (anchor : z ∈ i.code ∨ z ∈ i.reserved)
    (initial : i.initial (page z) = some b) (selected : mask.testBit (page x).val = true)
    (same : x % 8192 = z % 8192) :
    check i p ss ≠ .ok := by
  apply protected_write i p ss site edge store anchor (b := b.val * 8192 + z % 8192)
  · simp [affected,selected,same]
  · simp [bus,initial]

end PageImage
