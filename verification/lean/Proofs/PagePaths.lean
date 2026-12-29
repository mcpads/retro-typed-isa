import Proofs.PageImage

/-! Concrete path safety for a supplied HuC6280 graph. Each edge lists
the possible TAM effect at its source. Use mask zero for unchanged MPRs.
Unknown accumulator and initial values denote all their completions.
We assume the caller supplies every control edge and every logical byte.
The proof does not choose an iteration order or infer those inputs. -/
namespace PageImage
open PageMap

structure Edge where
  source : Site
  mask : Nat
  accumulator : Option Bank
  target : Site

structure Graph where
  sites : List Site
  entry : Site
  edges : List Edge

-- One register may be witnessed by a different incoming map than the
-- next. A missing estimate allows any concrete register value.
def Includes (ms : List Map) (m : Map) :=
  ∀ j, ∃ r ∈ ms, ∀ b, r j = some b → m j = some b

def Closed (g : Graph) (initial : Map) :=
  g.entry ∈ g.sites ∧ Includes g.entry.maps initial ∧
    ∀ e ∈ g.edges, e.source ∈ g.sites →
      e.target ∈ g.sites ∧ ∀ m ∈ e.source.maps,
        Includes e.target.maps (tam m e.mask e.accumulator)

-- Path steps use a *single* concrete accumulator for all selected
-- registers. They neither project nor merge sets of incoming maps.
inductive Reaches (g : Graph) (initial : Map) : Site → (Page → Bank) → Prop where
  | start {c : Page → Bank} : completes initial c → Reaches g initial g.entry c
  | step {e : Edge} {c : Page → Bank} {n : Bank} :
      Reaches g initial e.source c → e ∈ g.edges →
      (e.accumulator = none ∨ e.accumulator = some n) →
      Reaches g initial e.target (fun j => if e.mask.testBit j.val then n else c j)

-- The invariant survives arbitrary finite paths, including loop edges.
theorem represented {g : Graph} {initial : Map} {s : Site} {c : Page → Bank}
    (closed : Closed g initial) (path : Reaches g initial s c) :
    s ∈ g.sites ∧ ∀ j, ∃ r ∈ s.maps, ∀ b, r j = some b → c j = b := by
  induction path with
  | start complete =>
    refine ⟨closed.1,fun j => ?_⟩
    obtain ⟨r,hr,agree⟩ := closed.2.1 j
    exact ⟨r,hr,fun b hb => complete j b (agree b hb)⟩
  | @step e d n _ edge acc ih =>
    obtain ⟨target,transfer⟩ := closed.2.2 e edge ih.1
    refine ⟨target,fun j => ?_⟩
    obtain ⟨m,hm,prior⟩ := ih.2 j
    obtain ⟨r,hr,agree⟩ := transfer m hm j
    refine ⟨r,hr,fun b hb => ?_⟩
    have h := agree b hb
    unfold tam at h
    by_cases selected : e.mask.testBit j.val <;> simp [selected] at h ⊢
    · grind
    · exact prior b h

-- An omitted predecessor cannot be hidden by checking just one of the
-- other incoming maps, even if its own branches look consistent.
theorem missing_arrival {g : Graph} {initial : Map} {s : Site} {c : Page → Bank}
    (path : Reaches g initial s c) (j : Page)
    (missing : ∀ m ∈ s.maps, m j ≠ none ∧ m j ≠ some (c j)) :
    ¬ Closed g initial := by
  intro closed
  obtain ⟨m,hm,agree⟩ := (represented closed path).2 j
  obtain ⟨known,other⟩ := missing m hm
  cases h : m j with
  | none => exact known h
  | some b => exact other (by rw [agree b h,h])

def wire (c : Page → Bank) (x : Nat) := 8192 * (c (page x)).val + x % 8192

-- Every concrete address on every path must appear in the returned
-- alternatives. Consequently both permissions and pinned identities
-- hold for each actual byte, even when whole-map correlations are lost.
theorem path_safe {g : Graph} {i : Image} {p : Policy} {s : Site} {c : Page → Bank}
    (closed : Closed g i.initial) (path : Reaches g i.initial s c)
    (ok : check i p g.sites = .ok) :
    (∀ x ∈ s.fetch, x ∈ i.code ∧ wire c x ∈ addresses s.maps x ∧
      bus i.initial x = some (wire c x)) ∧
    (∀ a ∈ s.data, wire c a.logical ∈ addresses s.maps a.logical ∧
      p.logical a.write a.logical = true ∧ p.physical a.write (wire c a.logical) = true ∧
      (a.write = true → ∀ z, z ∈ i.code ∨ z ∈ i.reserved →
        z ≠ a.logical ∧ bus i.initial z ≠ some (wire c a.logical))) := by
  obtain ⟨site,cover⟩ := represented closed path
  have atSite := ((sound_and_complete ..).mp ok).2 _ site
  have exactByte (x : Nat) : ∃ m ∈ s.maps, ∀ y, bus m x = some y → wire c x = y := by
    obtain ⟨m,hm,agree⟩ := cover (page x)
    refine ⟨m,hm,fun y hy => ?_⟩
    obtain ⟨b,hb,rfl⟩ := Option.map_eq_some_iff.mp hy
    simp only [wire,agree b hb,Nat.mul_comm]
  constructor
  · intro x hx
    obtain ⟨m,hm,exactAt⟩ := exactByte x
    obtain ⟨code,y,eq,fixed⟩ := (atSite m hm).1 x hx
    rw [exactAt y eq]
    exact ⟨code,(address_iff ..).mpr ⟨m,hm,eq⟩,fixed⟩
  · intro a ha
    obtain ⟨m,hm,exactAt⟩ := exactByte a.logical
    obtain ⟨y,eq,logical,physical,separate⟩ := (atSite m hm).2 a ha
    rw [exactAt y eq]
    exact ⟨(address_iff ..).mpr ⟨m,hm,eq⟩,logical,physical,separate⟩

-- TAM #4 at $8020 can write either 4 or 255. Its successor reads
-- $402e. Checking only the first arrival in isolation would accept
-- a bus policy that excludes the second bank.
namespace Example

private def initial : Map := fun j => if j = 4 then some 7 else none
private def source := Site.mk [0x8020,0x8021] [initial] []
private def result (b : Bank) := tam initial 4 (some b)
private def target (lost : Bool) :=
  Site.mk [0x8022,0x8023,0x8024]
    (if lost then [result 4] else [result 4,result 255]) [⟨0x402e,false⟩]
private def edge (lost : Bool) (b : Bank) := Edge.mk source 4 (some b) (target lost)
private def graph (lost : Bool) :=
  Graph.mk [source,target lost] source [edge lost 4,edge lost 255]
private def image := Image.mk initial (List.range' 0x8020 5) []
private def firstOnly := Policy.mk (fun _ _ => true) (fun _ x => x == 4 * 8192 + 0x2e)
private def both := Policy.mk (fun _ _ => true)
  (fun _ x => x == 4 * 8192 + 0x2e || x == 255 * 8192 + 0x2e)

private theorem included {ms : List Map} {m : Map} (mem : m ∈ ms) : Includes ms m :=
  fun _ => ⟨m,mem,fun _ hb => hb⟩

example : Closed (graph false) initial ∧ check image both (graph false).sites = .ok ∧
    check image firstOnly (graph false).sites = .denied := by
  refine ⟨⟨by simp [graph],included (by simp [graph,source]),?_⟩,by decide,by decide⟩
  intro e he _
  simp [graph] at he
  rcases he with rfl | rfl <;>
    refine ⟨by simp [graph,edge],fun m hm => ?_⟩ <;>
    simp only [edge,source,List.mem_singleton] at hm <;> subst m <;>
    apply included <;> simp [edge,target,result]

example : check image firstOnly (graph true).sites = .ok ∧ ¬ Closed (graph true) initial := by
  have path : Reaches (graph true) initial (target true)
      (fun j => if (4 : Nat).testBit j.val then 255 else 7) := by
    apply Reaches.step (e := edge true 255) (c := fun _ => 7) (n := 255)
    · apply Reaches.start
      intro j b hb
      unfold initial at hb
      split at hb <;> simp_all
    · simp [graph]
    · exact Or.inr rfl
  refine ⟨by decide,missing_arrival path 2 ?_⟩
  simp only [target,if_true,List.mem_singleton]
  rintro m rfl
  decide

end Example

end PageImage
