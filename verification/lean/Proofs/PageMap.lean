import Proofs.MappedTransfers
import Proofs.RepeatTrace

/-! HuC6280 Hardware Manual §2.2, Fig. 2-2-1 and Tables 2-2-1/2.
The three page lines select the source of A13–A20. The low thirteen
address lines pass through. Each given map is fixed for the operation.
The TMA latch and a combination rule for multiple readers are absent
from the profile. See reference/profiles/6502.md and the supplement
https://github.com/pce-devel/huc/wiki/HuC6280-Instruction-Set .
A bus address alone establishes no board or device mapping. -/
namespace PageMap

abbrev Page := Fin 8
abbrev Bank := Fin 256
abbrev Map := Page → Option Bank

def page (x : Nat) : Page := Fin.ofNat 8 (x / 8192)
def bus (m : Map) (x : Nat) : Option Nat :=
  (m (page x)).map fun b => b.val * 8192 + x % 8192

-- A hardware observation records which MPR drove the upper address lines.
def lines (m : Map) (x y : Nat) : Prop :=
  ∃ (i : Page) (b : Bank), x / 8192 = i.val ∧ m i = some b ∧
    y / 8192 = b.val ∧ x % 8192 = y % 8192

private theorem selected {x : Nat} (h : x < 65536) : (page x).val = x / 8192 :=
  Nat.mod_eq_of_lt (by omega)

theorem translation (m : Map) {x : Nat} (h : x < 65536) (y : Nat) :
    bus m x = some y ↔ lines m x y := by
  rw [bus, Option.map_eq_some_iff]
  constructor
  · rintro ⟨b,hb,rfl⟩
    exact ⟨page x,b,(selected h).symm,hb,by omega,by omega⟩
  · rintro ⟨i,b,hi,hb,hu,hl⟩
    rw [show page x = i from Fin.ext ((selected h).trans hi)]
    exact ⟨b,hb,by omega⟩

theorem bus_width {m : Map} {x y : Nat} (eq : bus m x = some y) : y < 2097152 := by
  obtain ⟨b,_,rfl⟩ := Option.map_eq_some_iff.mp eq
  omega

-- Unknown pages are not interchangeable just because both lookups failed.
theorem alias_iff (m : Map) (x z : Nat) :
    (∃ y, bus m x = some y ∧ bus m z = some y) ↔
      x % 8192 = z % 8192 ∧ ∃ b, m (page x) = some b ∧ m (page z) = some b := by
  simp only [bus, Option.map_eq_some_iff]
  constructor
  · rintro ⟨_,⟨a,ha,rfl⟩,⟨b,hb,eq⟩⟩
    have same : b = a := Fin.ext (by omega)
    exact ⟨by omega,a,ha,same ▸ hb⟩
  · rintro ⟨h,b,hx,hz⟩
    exact ⟨_,⟨b,hx,rfl⟩,⟨b,hz,by omega⟩⟩

-- Every possible assignment of the unprovided registers must agree
-- before the projected address can be used as a known byte.
def completes (m : Map) (c : Page → Bank) := ∀ i b, m i = some b → c i = b

theorem determined (m : Map) (x y : Nat) :
    bus m x = some y ↔
      ∀ c, completes m c → (c (page x)).val * 8192 + x % 8192 = y := by
  constructor
  · intro h c hc
    obtain ⟨b,hb,rfl⟩ := Option.map_eq_some_iff.mp h
    rw [hc _ _ hb]
  · intro all
    have fill (b : Bank) := all (fun i => (m i).getD b)
      (fun i v hv => by simp [hv])
    have z := fill 0
    have o := fill 1
    cases hx : m (page x) <;> simp [bus,hx] at z o ⊢ <;> omega

-- Invalid selectors are distinct from a valid read with unknown data.
def readers (mask : Nat) := (List.finRange 8).filter fun i => mask.testBit i.val

def tma (m : Map) (mask : Nat) : Option (Option Bank) :=
  match readers mask with
  | [i] => some (m i)
  | _ => none

def tam (m : Map) (mask : Nat) (a : Option Bank) : Map :=
  fun i => if mask.testBit i.val then a else m i

theorem one_reader (m : Map) (mask : Nat) (v : Option Bank) :
    tma m mask = some v ↔
      ∃ i : Page, (∀ j : Page, mask.testBit j.val = true ↔ j = i) ∧ m i = v := by
  have mem (j : Page) : mask.testBit j.val = true ↔ j ∈ readers mask := by
    simp [readers]
  have unique : (readers mask).Nodup :=
    List.Nodup.sublist List.filter_sublist (by decide)
  simp only [mem, tma]
  cases h : readers mask with
  | nil => simp
  | cons i tail =>
    cases tail with
    | nil =>
      simp only [List.mem_singleton, Option.some.injEq]
      constructor
      · exact fun eq => ⟨i, fun _ => Iff.rfl, eq⟩
      · rintro ⟨j,hj,hv⟩
        exact (hj i).mp rfl ▸ hv
    | cons j rest =>
      rw [h] at unique
      have ne := (List.nodup_cons.mp unique).1
      simp only [List.mem_cons] at ne ⊢
      grind

-- The same accumulator value flows to every selected page. Unknown A
-- can lose that correlation in the resulting partial map.
theorem tam_sound {m : Map} {c : Page → Bank} {a : Option Bank} {n : Bank}
    (known : completes m c) (acc : a = none ∨ a = some n) (mask : Nat) :
    completes (tam m mask a) (fun i => if mask.testBit i.val then n else c i) := by
  intro i b h
  unfold tam at h
  by_cases hi : mask.testBit i.val <;> simp [hi] at h ⊢
  · grind
  · exact known _ _ h

theorem affected (m : Map) (mask : Nat) (a : Option Bank) (x : Nat) :
    bus (tam m mask a) x =
      if mask.testBit (page x).val then a.map (fun b => b.val * 8192 + x % 8192)
      else bus m x := by
  simp only [bus,tam]
  split <;> rfl

-- Intersect a half-open range with each logical page. One nonempty
-- intersection gives one window, even if the next bank is adjacent.
structure Span where
  first : Nat
  stop : Nat

def Span.contains (s : Span) (x : Nat) := s.first ≤ x ∧ x < s.stop

def clip (s : Span) (i : Page) : Span :=
  ⟨max s.first (8192 * i.val), min s.stop (8192 * (i.val + 1))⟩

theorem clipped (s : Span) (i : Page) (x : Nat) :
    (clip s i).contains x ↔ s.contains x ∧ x / 8192 = i.val := by
  simp only [Span.contains,clip]
  omega

structure Window where
  logical : Span
  space : Nat
  offset : Nat

def windows (m : Map) (s : Span) (space : Nat) : List Window :=
  (List.finRange 8).filterMap fun i =>
    let r := clip s i
    if r.first < r.stop then
      (m i).map fun b => ⟨r, space, 8192 * b.val + (r.first - 8192 * i.val)⟩
    else none

def Window.points (w : Window) (x : Nat) (p : MappedTransfers.Byte) :=
  w.logical.contains x ∧ MappedTransfers.key w.space w.offset w.logical.first x = p

theorem byte_coverage (m : Map) {s : Span} (fits : s.stop ≤ 65536)
    (space x k y : Nat) :
    (∃ w ∈ windows m s space, w.points x (k,y)) ↔
      s.contains x ∧ space = k ∧ bus m x = some y := by
  constructor
  · rintro ⟨w,hw,hit⟩
    obtain ⟨i,_,hi⟩ := List.mem_filterMap.mp hw
    dsimp only at hi
    split at hi
    · obtain ⟨b,hb,rfl⟩ := Option.map_eq_some_iff.mp hi
      obtain ⟨hx,heq⟩ := hit
      simp only [MappedTransfers.key, Prod.mk.injEq,clip] at heq
      obtain ⟨inSpan,idx⟩ := (clipped s i x).mp hx
      refine ⟨inSpan,heq.1,?_⟩
      unfold Span.contains at inSpan
      exact (translation m (by omega) y).mpr ⟨i,b,idx,hb,by omega,by omega⟩
    · contradiction
  · rintro ⟨hx,rfl,eq⟩
    obtain ⟨i,b,idx,hb,top,low⟩ := (translation m (Nat.lt_of_lt_of_le hx.2 fits) y).mp eq
    have inside := (clipped s i x).mpr ⟨hx,idx⟩
    have ne := Nat.lt_of_le_of_lt inside.1 inside.2
    refine ⟨⟨clip s i,space,8192 * b.val + ((clip s i).first - 8192 * i.val)⟩,
      List.mem_filterMap.mpr ⟨i,List.mem_finRange i,by simp [ne,hb]⟩,inside,?_⟩
    simp only [MappedTransfers.key,Prod.mk.injEq,clip]
    unfold Span.contains at hx
    refine ⟨trivial,?_⟩
    omega

theorem ordered (m : Map) (s : Span) (space : Nat) :
    (windows m s space).Pairwise (fun a b => a.logical.stop ≤ b.logical.first) := by
  have sorted : (List.finRange 8).Pairwise (fun i j => i.val < j.val) := by decide
  apply List.pairwise_filterMap.mpr
  apply sorted.imp
  intro i j lt a ha b hb
  dsimp only at ha hb
  split at ha <;> try contradiction
  split at hb <;> try contradiction
  obtain ⟨_,_,rfl⟩ := Option.map_eq_some_iff.mp ha
  obtain ⟨_,_,rfl⟩ := Option.map_eq_some_iff.mp hb
  simp only [clip]
  omega

-- Only the first byte of each missing intersection is a candidate for
-- the first unavailable byte. Compare their minimum with every byte.
def gaps (m : Map) (s : Span) : List Nat :=
  (List.finRange 8).filterMap fun i =>
    let r := clip s i
    if r.first < r.stop ∧ m i = none then some r.first else none

private theorem gap_in {m : Map} {s : Span} {y : Nat} (h : y ∈ gaps m s) :
    s.contains y ∧ bus m y = none := by
  obtain ⟨i,_,hi⟩ := List.mem_filterMap.mp h
  dsimp only at hi
  split at hi
  · rename_i test
    cases hi
    have inside := (clipped s i _).mp ⟨Nat.le_refl _,test.1⟩
    have bound : (clip s i).first < 65536 := by have := inside.2; omega
    have id : page (clip s i).first = i := Fin.ext ((selected bound).trans inside.2)
    exact ⟨inside.1,by simp [bus,id,test.2]⟩
  · contradiction

private theorem gap_le {m : Map} {s : Span} (fits : s.stop ≤ 65536) {x : Nat}
    (hx : s.contains x) (h : bus m x = none) : ∃ y ∈ gaps m s, y ≤ x := by
  have sel := selected (Nat.lt_of_lt_of_le hx.2 fits)
  have inside := (clipped s (page x) x).mpr ⟨hx,sel.symm⟩
  have ne := Nat.lt_of_le_of_lt inside.1 inside.2
  simp only [bus,Option.map_eq_none_iff] at h
  exact ⟨_,List.mem_filterMap.mpr ⟨page x,List.mem_finRange _,by simp [h,ne]⟩,inside.1⟩

theorem first_missing (m : Map) {s : Span} (fits : s.stop ≤ 65536) (x : Nat) :
    (gaps m s).min? = some x ↔ s.contains x ∧ bus m x = none ∧
      ∀ z, s.contains z → bus m z = none → x ≤ z := by
  rw [List.min?_eq_some_iff]
  constructor
  · rintro ⟨mem,least⟩
    refine ⟨(gap_in mem).1,(gap_in mem).2,?_⟩
    intro z hz eq
    obtain ⟨y,hy,h⟩ := gap_le fits hz eq
    exact Nat.le_trans (least y hy) h
  · rintro ⟨hx,eq,least⟩
    have le (y) (hy : y ∈ gaps m s) := least y (gap_in hy).1 (gap_in hy).2
    obtain ⟨y,hy,lt⟩ := gap_le fits hx eq
    exact ⟨Nat.le_antisymm lt (le y hy) ▸ hy,le⟩

theorem complete (m : Map) {s : Span} (fits : s.stop ≤ 65536) :
    (gaps m s).min? = none ↔ ∀ x, s.contains x → ∃ y, bus m x = some y := by
  rw [List.min?_eq_none_iff]
  constructor
  · intro h x hx
    cases eq : bus m x with
    | some y => exact ⟨y,rfl⟩
    | none =>
      obtain ⟨y,mem,_⟩ := gap_le fits hx eq
      exact (List.ne_nil_of_mem mem h).elim
  · intro h
    apply List.eq_nil_iff_forall_not_mem.mpr
    intro x mem
    obtain ⟨y,hy⟩ := h x (gap_in mem).1
    cases (gap_in mem).2.symm.trans hy

inductive Projection where
  | outside
  | unmapped (first : Nat)
  | ready (views : List Window)

def project (m : Map) (s : Span) (space : Nat) :=
  if s.first < s.stop ∧ s.stop ≤ 65536 then
    match (gaps m s).min? with
    | some x => Projection.unmapped x
    | none => .ready (windows m s space)
  else .outside

-- The range test is independent of the mapper. In particular the byte
-- after FFFFh cannot be satisfied by a mapping of logical address zero.
theorem admission (m : Map) (s : Span) (space : Nat) (ws : List Window) :
    project m s space = .ready ws ↔
      (s.first < s.stop ∧ s.stop ≤ 65536) ∧
      (∀ x, s.contains x → ∃ y, bus m x = some y) ∧ windows m s space = ws := by
  unfold project
  split <;> rename_i h
  · rw [← complete m h.2]
    cases (gaps m s).min? <;> simp [h.1,h.2]
  · simp only [h, false_and, reduceCtorEq]

theorem absent (m : Map) (s : Span) (space x : Nat) :
    project m s space = .unmapped x ↔
      (s.first < s.stop ∧ s.stop ≤ 65536) ∧ s.contains x ∧ bus m x = none ∧
      ∀ z, s.contains z → bus m z = none → x ≤ z := by
  unfold project
  split <;> rename_i h
  · rw [← first_missing m h.2]
    cases (gaps m s).min? <;> simp [h.1,h.2]
  · simp only [h, false_and, reduceCtorEq]

-- Hardware Manual §2.1, Table 2-1-1. An ordinary read can depend on
-- any earlier write. A pull only conflicts with writes strictly later
-- than its own intended save. None denotes a store.
structure Event where
  logical : Nat
  since : Option Nat

private def pairs (n : Nat) (src dst : Nat → Nat) : List Event :=
  (List.range n).flatMap (fun j => [⟨src j,some 0⟩,⟨dst j,none⟩])

def sequence (sp n : Nat) (src dst : Nat → Nat) : List Event :=
  (List.range 3).map (fun i => ⟨Repeat.push sp i, none⟩) ++
  pairs n src dst ++
  (List.range 3).map (fun i => ⟨Repeat.pull sp i,some (3-i)⟩)

private theorem size (n : Nat) (src dst : Nat → Nat) : (pairs n src dst).length = 2*n := by
  induction n with
  | zero => rfl
  | succ n ih =>
    unfold pairs at ih ⊢
    rw [List.range_succ,List.flatMap_append,List.length_append,ih]
    simp [Nat.mul_succ]

private theorem step (n : Nat) (src dst : Nat → Nat) (i : Nat) (hi : i < n) :
    (pairs n src dst)[2*i]? = some ⟨src i,some 0⟩ ∧
    (pairs n src dst)[2*i+1]? = some ⟨dst i,none⟩ := by
  induction n with
  | zero => omega
  | succ n ih =>
    have last : pairs (n+1) src dst = pairs n src dst ++ [⟨src n,some 0⟩,⟨dst n,none⟩] := by
      simp [pairs,List.range_succ]
    rw [last]
    by_cases prior : i < n
    · rw [List.getElem?_append_left (by rw [size]; omega),
          List.getElem?_append_left (by rw [size]; omega)]
      exact ih prior
    · have : i = n := by omega
      subst n
      simp [size]

-- The permission check is insensitive to event order. Verify the
-- individual times separately for the dependency check.
theorem timeline (sp n : Nat) (src dst : Nat → Nat) :
    let es := sequence sp n src dst
    es.length = 6+2*n ∧
    (∀ k < 3, es[k]? = some ⟨Repeat.push sp k,none⟩ ∧
      es[3+2*n+k]? = some ⟨Repeat.push sp (2-k),some (3-k)⟩) ∧
    (∀ i < n, es[3+2*i]? = some ⟨src i,some 0⟩ ∧ es[4+2*i]? = some ⟨dst i,none⟩) := by
  simp only [sequence, List.length_append,List.length_map,List.length_range,size]
  refine ⟨by omega,?_,?_⟩
  · intro k hk
    simp only [List.getElem?_append,List.length_map,List.length_range,List.length_append,
      size,if_pos hk,if_pos (show k < 3+2*n by omega),
      if_neg (show ¬ 3+2*n+k < 3+2*n by omega),Nat.add_sub_cancel_left,
      List.getElem?_map,List.getElem?_range hk,Option.map_some, Repeat.stack_pair sp k hk]
    exact ⟨trivial,trivial⟩
  · intro i hi
    have h1 := (step n src dst i hi).1
    have h2 := (step n src dst i hi).2
    simp only [List.getElem?_append,List.length_map,List.length_range,List.length_append,
      size,if_pos (show 3+2*i < 3+2*n by omega),if_pos (show 4+2*i < 3+2*n by omega),
      if_neg (show ¬ 3+2*i < 3 by omega),if_neg (show ¬ 4+2*i < 3 by omega),
      Nat.add_sub_cancel_left,show 4+2*i-3 = 2*i+1 by omega]
    exact ⟨h1,h2⟩

def permit (m : Map) (es : List Event) (protectedBytes : List Nat)
    (read write : Nat → Bool) :=
  protectedBytes.all (fun p => (bus m p).isSome) &&
  es.all fun e => (bus m e.logical).any fun y =>
    if e.since.isSome then read e.logical
    else write e.logical && protectedBytes.all fun p => bus m p != some y

-- The adjudication requires known bus lines even for a protected
-- location never reached by its logical address in this instruction.
theorem permissions (m : Map) (sp n : Nat) (src dst : Nat → Nat)
    (ps : List Nat) (rd wr : Nat → Bool) :
    permit m (sequence sp n src dst) ps rd wr = true ↔
    (∀ p ∈ ps, ∃ b, bus m p = some b) ∧
    (∀ t x, Repeat.Trace.reads sp n src t x →
      ∃ b, bus m x = some b ∧ rd x = true) ∧
    (∀ t x, Repeat.Trace.writes sp n dst t x →
      ∃ b, bus m x = some b ∧ wr x = true ∧ ∀ p ∈ ps, bus m p ≠ some b) := by
  simp only [permit, sequence, pairs, Bool.and_eq_true, List.all_append, List.all_eq_true,
    List.mem_map, List.mem_flatMap, List.mem_range, List.mem_cons, List.not_mem_nil,
    or_false, Option.isSome_iff_exists, Option.any_eq_true]
  constructor
  · rintro ⟨hp,⟨save,body⟩,restore⟩
    refine ⟨hp,?_,?_⟩
    · intro t x h
      rcases h with ⟨i,hi,_,rfl⟩ | ⟨k,hk,_,rfl⟩
      · simpa using body _ ⟨i,hi,.inl rfl⟩
      · simpa using restore _ ⟨k,hk,rfl⟩
    · intro t x h
      rcases h with ⟨k,hk,_,rfl⟩ | ⟨i,hi,_,rfl⟩
      · simpa using save _ ⟨k,hk,rfl⟩
      · simpa using body _ ⟨i,hi,.inr rfl⟩
  · rintro ⟨hp,read,write⟩
    refine ⟨hp,⟨?_,?_⟩,?_⟩
    · rintro _ ⟨k,hk,rfl⟩
      simpa using write _ _ (.inl ⟨k,hk,rfl,rfl⟩)
    · rintro _ ⟨i,hi,h⟩
      rcases h with rfl | rfl
      · simpa using read _ _ (.inl ⟨i,hi,rfl,rfl⟩)
      · simpa using write _ _ (.inr ⟨i,hi,rfl,rfl⟩)
    · rintro _ ⟨k,hk,rfl⟩
      simpa using read _ _ (.inr ⟨k,hk,rfl,rfl⟩)

-- Reuse the independently proved minimum over pairs of events. Reject
-- an incomplete projection even when the conflict would be earlier.
def trace (m : Map) (es : List Event) (space : Nat) : MappedTransfers.Trace where
  len := es.length
  write := fun i => do
    let e ← es[i]?
    if e.since.isSome then none else return ⟨space, ← bus m e.logical⟩
  read := fun i => do
    let e ← es[i]?
    let k ← e.since
    return ⟨(space, ← bus m e.logical),k⟩

def dependency (m : Map) (es : List Event) (space : Nat) :=
  if es.all (fun e => (bus m e.logical).isSome) then
    some (MappedTransfers.first (trace m es space))
  else none

-- An independent witness refers to an earlier write in the same bank
-- at the same offset. It does not use the translated event trace.
def hazard (m : Map) (es : List Event) (r w : Nat) : Prop :=
  w < r ∧ ∃ x y k, es[r]? = some ⟨x,some k⟩ ∧ es[w]? = some ⟨y,none⟩ ∧
    k ≤ w ∧ x % 8192 = y % 8192 ∧ ∃ b, m (page x) = some b ∧ m (page y) = some b

theorem conflict (m : Map) (es : List Event) (space r w : Nat) :
    MappedTransfers.interferes (trace m es space) r w ↔ hazard m es r w := by
  cases hr : es[r]? with
  | none => simp [MappedTransfers.interferes,trace,hazard,hr]
  | some a =>
    have bound := (List.getElem?_eq_some_iff.mp hr).choose
    rcases a with ⟨x,_|k⟩
    · simp [MappedTransfers.interferes,trace,hazard,hr]
    cases hw : es[w]? with
    | none => simp [MappedTransfers.interferes,trace,hazard,hw]
    | some b =>
      rcases b with ⟨y,_|j⟩
      · simp [MappedTransfers.interferes,trace,hazard,hw,bound,
          Option.bind_eq_some_iff,← alias_iff]
        grind
      · simp [MappedTransfers.interferes,trace,hazard,hw]

theorem checked_relation (m : Map) (es : List Event) (space r w : Nat) :
    dependency m es space = some (some (r,w)) ↔
      (∀ e ∈ es, ∃ b, bus m e.logical = some b) ∧
      hazard m es r w ∧
      ∀ i j, hazard m es i j → r ≤ i ∧ (r = i → w ≤ j) := by
  unfold dependency
  split <;> rename_i h <;> simp only [List.all_eq_true, Option.isSome_iff_exists] at h
  · simp only [Option.some.injEq, MappedTransfers.earliest, and_iff_right h, conflict]
  · simp only [h, reduceCtorEq, false_and]

end PageMap
