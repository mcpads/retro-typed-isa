import Proofs.PagePaths

/-! HuC6280 Hardware Manual §§2.1–2.2, Table 2-1-1. An uninterrupted
transfer uses a fixed set of mapping registers. Three temporary saves
precede the payload and three pulls follow it. Use the instruction
summary for TII and the Y, A, X push order documented at
https://github.com/pce-devel/huc/wiki/HuC6280-Instruction-Set .

The caller supplies possible S values, incoming maps, code and policy.
Permissions describe the memory traffic, including repeated addresses.
They do not guarantee that a later pull finds the original value. -/
namespace PageTransfers
open PageMap PageImage

structure Copy where
  length : Nat
  src : Nat → Nat
  dst : Nat → Nat

def block (src dst counter : Nat) (read write : Repeat.Motion) : Copy :=
  ⟨Repeat.count counter,Repeat.address 0 65536 src read,Repeat.address 0 65536 dst write⟩

-- The reference machine advances each cursor after every byte.
-- The first test of the 16-bit counter follows the first transfer.
theorem cursors (src dst counter : Nat) (read write : Repeat.Motion) (j : Nat) :
    let c := block src dst counter read write
    c.src j = (Repeat.walk src 65536 read j).toNat ∧
    c.dst j = (Repeat.walk dst 65536 write j).toNat ∧
    (∀ k, 0 < k → k ≤ c.length → counter < 65536 →
      (Repeat.remaining counter k = 0 ↔ k = c.length)) := by
  refine ⟨?_,?_,fun _ h bound word => Repeat.reaches_zero word h bound⟩ <;>
    simp [block,Repeat.address,Repeat.indexed]

-- Separate the entry saves and exit pulls from the payload.
-- The payload uses no stack register. In particular a second S at a
-- join must not cause a second copy of each data read or write.
def atTime (c : Copy) (stacks : List Nat) (t : Nat) : List Access :=
  if t < 3 then stacks.map fun s => ⟨Repeat.push s t,true⟩
  else if t < 3 + 2*c.length then
    let j := (t-3)/2
    if t % 2 = 1 then [⟨c.src j,false⟩] else [⟨c.dst j,true⟩]
  else stacks.map fun s => ⟨Repeat.pull s (t-(3+2*c.length)),false⟩

def events (c : Copy) (stacks : List Nat) : List (Nat × Access) :=
  (List.range (6+2*c.length)).flatMap fun t => (atTime c stacks t).map (t,·)

-- The reference chronology uses the forward event times from Repeat.Trace.
def During (c : Copy) (s t x : Nat) (write : Bool) : Prop :=
  if write then Repeat.Trace.writes s c.length c.dst t x
  else Repeat.Trace.reads s c.length c.src t x

theorem payload (c : Copy) (stacks : List Nat) (j : Nat) (hj : j < c.length) :
    atTime c stacks (3+2*j) = [⟨c.src j,false⟩] ∧
    atTime c stacks (4+2*j) = [⟨c.dst j,true⟩] := by
  simp only [atTime, if_neg (show ¬3+2*j < 3 by omega), if_neg (show ¬4+2*j < 3 by omega),
    if_pos (show 3+2*j < 3+2*c.length by omega),if_pos (show 4+2*j < 3+2*c.length by omega),
    if_pos (show (3+2*j)%2 = 1 by omega),if_neg (show (4+2*j)%2 ≠ 1 by omega),
    show (3+2*j-3)/2 = j by omega,show (4+2*j-3)/2 = j by omega]
  exact ⟨trivial,trivial⟩

theorem scratch (c : Copy) (stacks : List Nat) (k : Nat) (hk : k < 3) :
    atTime c stacks k = stacks.map (fun s => ⟨Repeat.push s k,true⟩) ∧
    atTime c stacks (3+2*c.length+k) = stacks.map (fun s => ⟨Repeat.pull s k,false⟩) := by
  simp [atTime,hk,show ¬3+2*c.length+k < 3 by omega,
    show ¬3+2*c.length+k < 3+2*c.length by omega]

theorem multiplicity (c : Copy) (stacks : List Nat) :
    (events c stacks).length = 6*stacks.length + 2*c.length := by
  have segment (base count width : Nat)
      (h : ∀ j < count, (atTime c stacks (base+j)).length = width) :
      ((List.range count).map (fun j => (atTime c stacks (base+j)).length)).sum =
        count * width := by
    rw [List.map_congr_left (g := Function.const Nat width)
      (fun j hj => h j (List.mem_range.mp hj)),List.map_const,List.length_range,List.sum_replicate_nat]
  have save := segment 0 3 stacks.length (fun j hj => by
    rw [Nat.zero_add,(scratch _ _ _ hj).1,List.length_map])
  have pull := segment (3+2*c.length) 3 stacks.length (fun j hj => by
    rw [(scratch _ _ _ hj).2,List.length_map])
  have body := segment 3 (2*c.length) 1 (fun j hj => by
    simp only [atTime, if_neg (show ¬3+j < 3 by omega),
      if_pos (show 3+j < 3+2*c.length by omega)]
    split <;> rfl)
  simp only [Nat.zero_add] at save
  rw [events,List.length_flatMap,show 6+2*c.length = 3+2*c.length+3 by omega,
    List.range_add (n := 3+2*c.length),List.range_add (n := 3)]
  simp only [List.map_append,List.map_map,Function.comp_def,List.length_map,
    List.sum_append,save,pull,body]
  omega

-- This follows without enumerating the zero-counter transfer.
theorem zero_counter (src dst : Nat) (read write : Repeat.Motion) (stacks : List Nat) :
    (events (block src dst 0 read write) stacks).length = 6*stacks.length + 131072 := by
  rw [multiplicity]
  rfl

theorem event_iff (c : Copy) (stacks : List Nat) (known : stacks ≠ [])
    (t x : Nat) (w : Bool) :
    (t,⟨x,w⟩) ∈ events c stacks ↔ ∃ s ∈ stacks, During c s t x w := by
  simp only [events,List.mem_flatMap,List.mem_range,List.mem_map,Prod.mk.injEq]
  constructor
  · rintro ⟨u,bound,a,ha,rfl,rfl⟩
    unfold atTime at ha
    split at ha
    · obtain ⟨s,hs,h⟩ := List.mem_map.mp ha
      cases h
      exact ⟨s,hs,.inl ⟨_,by assumption,rfl,rfl⟩⟩
    split at ha
    · obtain ⟨s,hs⟩ := List.exists_mem_of_ne_nil stacks known
      split at ha
      · cases List.mem_singleton.mp ha
        exact ⟨s,hs,.inl ⟨(u-3)/2,by omega,by omega,rfl⟩⟩
      · cases List.mem_singleton.mp ha
        exact ⟨s,hs,.inr ⟨(u-3)/2,by omega,by omega,rfl⟩⟩
    · obtain ⟨s,hs,h⟩ := List.mem_map.mp ha
      cases h
      exact ⟨s,hs,.inr ⟨u-(3+2*c.length),by omega,by omega,rfl⟩⟩
  · rintro ⟨s,hs,h⟩
    refine ⟨t,?_,_,?_,rfl,rfl⟩
    · cases w <;> rcases h with ⟨k,hk,rfl,_⟩ | ⟨j,hj,rfl,_⟩ <;> omega
    · cases w
      · rcases h with ⟨j,hj,rfl,rfl⟩ | ⟨k,hk,rfl,rfl⟩
        · simp [(payload c stacks j hj).1]
        · rw [(scratch c stacks k hk).2]
          exact List.mem_map.mpr ⟨s,hs,rfl⟩
      · rcases h with ⟨k,hk,rfl,rfl⟩ | ⟨j,hj,rfl,rfl⟩
        · rw [(scratch c stacks _ hk).1]
          exact List.mem_map.mpr ⟨s,hs,rfl⟩
        · simp [(payload c stacks j hj).2]

structure Visit where
  time : Nat
  logical : Nat
  physical : Nat
  write : Bool

def projectEvents (ms : List Map) (es : List (Nat × Access)) : List Visit :=
  es.flatMap fun (t,a) => (addresses ms a.logical).map fun y => ⟨t,a.logical,y,a.write⟩

theorem projected (ms : List Map) (es : List (Nat × Access)) (t x y : Nat) (w : Bool) :
    ⟨t,x,y,w⟩ ∈ projectEvents ms es ↔
      (t,⟨x,w⟩) ∈ es ∧ ∃ m ∈ ms, bus m x = some y := by
  simp only [projectEvents,List.mem_flatMap,List.mem_map,Prod.exists,Visit.mk.injEq,address_iff]
  constructor
  · rintro ⟨_,⟨_,_⟩,prior,_,addr,rfl,rfl,rfl,rfl⟩
    exact ⟨prior,addr⟩
  · rintro ⟨prior,addr⟩
    exact ⟨t,⟨x,w⟩,prior,y,addr,rfl,rfl,rfl,rfl⟩

theorem visits (c : Copy) (stacks : List Nat) (known : stacks ≠ [])
    (ms : List Map) (t x y : Nat) (w : Bool) :
    ⟨t,x,y,w⟩ ∈ projectEvents ms (events c stacks) ↔
      (∃ s ∈ stacks, During c s t x w) ∧ ∃ m ∈ ms, bus m x = some y := by
  rw [projected,event_iff c stacks known]

-- A possible trailing scalar access uses the same map, provided no
-- intervening instruction changes it. Its operand numbering restarts.
structure Plan where
  copy : Copy
  stacks : List Nat
  front : List Site
  fetch : List Nat
  maps : List Map
  trailing : List Access

def Plan.data (d : Plan) := ((events d.copy d.stacks).map Prod.snd) ++ d.trailing

def verify (i : Image) (p : Policy) (d : Plan) : Verdict :=
  if d.stacks.isEmpty then .denied
  else check i p (resume d.front d.fetch d.maps d.data)

def report (d : Plan) :=
  projectEvents d.maps (events d.copy d.stacks) ++ projectEvents d.maps (d.trailing.zipIdx.map Prod.swap)

theorem reported (d : Plan) (known : d.stacks ≠ []) (t x y : Nat) (w : Bool) :
    ⟨t,x,y,w⟩ ∈ report d ↔
      ((∃ s ∈ d.stacks, During d.copy s t x w) ∨ d.trailing[t]? = some ⟨x,w⟩) ∧
      ∃ m ∈ d.maps, bus m x = some y := by
  rw [report,List.mem_append,visits _ _ known,projected]
  simp only [List.mem_map,List.mem_zipIdx_iff_getElem?,Prod.exists,Prod.swap,Prod.mk.injEq]
  grind

theorem stack_pair (d : Plan) {s k y : Nat} {m : Map}
    (sp : s ∈ d.stacks) (slot : k < 3) (active : m ∈ d.maps)
    (atSave : bus m (Repeat.push s k) = some y) :
    ⟨k,Repeat.push s k,y,true⟩ ∈ report d ∧
    ⟨3+2*d.copy.length+(2-k),Repeat.push s k,y,false⟩ ∈ report d := by
  have known := List.ne_nil_of_mem sp
  rw [reported d known,reported d known]
  refine ⟨⟨.inl ⟨s,sp,.inl ⟨k,slot,rfl,rfl⟩⟩,m,active,atSave⟩,
    .inl ⟨s,sp,.inr ⟨2-k,by omega,rfl,?_⟩⟩,m,active,atSave⟩
  rw [Repeat.stack_pair s (2-k) (by omega),show 2-(2-k) = k by omega]

theorem verified (i : Image) (p : Policy) (d : Plan) :
    verify i p d = .ok ↔
      d.stacks ≠ [] ∧ check i p d.front = .ok ∧
      ∀ m ∈ d.maps, (∀ x ∈ d.fetch, Stable i m x) ∧
        (∀ a ∈ d.trailing, Granted i p m a) ∧
        (∀ s ∈ d.stacks, ∀ t x w, During d.copy s t x w → Granted i p m ⟨x,w⟩) := by
  unfold verify
  by_cases known : d.stacks = []
  · simp [known]
  simp only [List.isEmpty_iff,known,if_false,ne_eq,not_false_eq_true,true_and,suffix_iff]
  refine and_congr_right fun _ => forall_congr' fun m => forall_congr' fun _ => ?_
  refine and_congr_right fun _ => ?_
  simp only [Plan.data,List.forall_mem_append,List.forall_mem_map,Prod.forall]
  constructor
  · rintro ⟨body,extra⟩
    refine ⟨extra,fun s hs t x w during => ?_⟩
    exact body t ⟨x,w⟩ ((event_iff _ _ known ..).mpr ⟨s,hs,during⟩)
  · rintro ⟨extra,body⟩
    refine ⟨?_,extra⟩
    rintro t ⟨x,w⟩ h
    obtain ⟨s,hs,during⟩ := (event_iff _ _ known ..).mp h
    exact body s hs t x w during

-- Join incoming maps independently of the incoming S alternatives.
theorem joined (i : Image) (p : Policy) (d : Plan) (left right : List Map) :
    verify i p {d with maps := left ++ right} = .ok ↔
      verify i p {d with maps := left} = .ok ∧ verify i p {d with maps := right} = .ok := by
  simp only [verified,List.forall_mem_append]
  grind

-- A concrete execution can only choose bytes in the admitted report,
-- including the temporary stack traffic. No map/S correlation is needed.
theorem path_event {g : Graph} {i : Image} {p : Policy} {d : Plan} {c : Page → Bank}
    (closed : Closed g i.initial)
    (path : Reaches g i.initial ⟨d.fetch,d.maps,d.data⟩ c)
    (ok : check i p g.sites = .ok)
    {s t x : Nat} {w : Bool} (stack : s ∈ d.stacks) (event : During d.copy s t x w) :
    ⟨t,x,wire c x,w⟩ ∈ report d ∧ p.logical w x = true ∧ p.physical w (wire c x) = true ∧
      (w = true → ∀ z, z ∈ i.code ∨ z ∈ i.reserved →
        z ≠ x ∧ bus i.initial z ≠ some (wire c x)) := by
  have known := List.ne_nil_of_mem stack
  have seen := (event_iff d.copy _ known t x w).mpr ⟨s,stack,event⟩
  have operand : ⟨x,w⟩ ∈ d.data :=
    List.mem_append_left _ (List.mem_map.mpr ⟨_,seen,rfl⟩)
  obtain ⟨addr,legal⟩ := (path_safe closed path ok).2 _ operand
  refine ⟨(reported d known ..).mpr ⟨.inl ⟨s,stack,event⟩,?_⟩,legal⟩
  exact (address_iff ..).mp addr

namespace Example

private def initial (j : Page) : Option Bank :=
  [none,some 9,some 3,some 4,some 5,some 7,none,some 7].get j
private def image := Image.mk initial (List.range' 0xe100 12) [0xe001]
private def grant := Policy.mk (fun _ _ => true) (fun _ _ => true)
private def after (a : Bank) := tam initial 0x20 (some a)
private def tii (a : Bank) (dst : Nat) : Plan :=
  ⟨block 0x5fff dst 3 .up .up,[255],[⟨List.range' 0xe100 4,[initial],[]⟩],
    List.range' 0xe104 8,[after a],[]⟩

-- The third write aliases the protected byte only on one incoming arm.
example : verify image grant (tii 6 0x9fff) = .ok ∧
    bus (after 6) 0xa001 = some 0xc001 ∧
    verify image grant (tii 7 0x9fff) = .alias ∧
    bus (after 7) 0xa001 = some 0xe001 ∧
    verify image grant {tii 6 0x9fff with maps := [after 6,after 7]} = .alias := by
  decide

-- A permitted payload write at $a1ff can still overwrite the Y save at
-- $21ff. The restore at time 11 depends on the write at time 4.
example : verify image grant (tii 9 0xa1ff) = .ok ∧
    dependency (after 9) (sequence 255 3 (· + 0x5fff) (· + 0xa1ff)) 0 =
      some (some (11,4)) := by
  decide

end Example

end PageTransfers
