import Proofs.CallLimits
import Proofs.StackStorage

/-! Storage for a selected word-function entry. Its calling convention
passes the incoming continuation in a register. Each suspended depth
and each terminal cost in CallLimits consumes private bytes below SP.
Incoming argument bytes and outputs saved for the caller remain distinct.

Use mathematical addresses and individual byte identities. The caller
supplies a stable partial map from already validated windows, the whole
fixed inventory (even for unreachable bodies), and any protected bytes.
A stack reservation grants no access to a device or an external routine. -/

namespace CallStorage
open StackStorage

structure Entry where
  sp : Nat
  alignment : Nat
  peak : Nat
  arguments : Nat
  saves : List Nat

def Entry.cut (e : Entry) : Int := e.sp

-- The last alternative is a four-byte save at one declared offset.
-- There are no obligations on the gaps between saves.
def Required (e : Entry) (a : Int) :=
  Private e.cut e.peak a ∨ Incoming e.cut e.arguments a ∨
  ∃ off ∈ e.saves, ∃ i : Nat, i < 4 ∧ a = e.cut + off + i

theorem required_iff (e : Entry) (a : Int) :
    Required e a ↔ (e.sp : Int) - e.peak ≤ a ∧ a < (e.sp : Int) + e.arguments ∨
      ∃ off ∈ e.saves, (e.sp : Int) + off ≤ a ∧ a < (e.sp : Int) + off + 4 := by
  unfold Required
  rw [← or_assoc, exactly_once, Entry.cut]
  refine or_congr Iff.rfl ?_
  constructor
  · rintro ⟨off,member,i,hi,eq⟩
    exact ⟨off,member,by omega⟩
  · rintro ⟨off,member,lo,hi⟩
    exact ⟨off,member,(a - e.sp - off).toNat,by omega,by omega⟩

-- A private byte is required precisely when some legal chain can
-- charge that ordinal. External maxima are declared allowances.
open CallLimits in
theorem chain_byte {g : Program} {rank : Nat → Nat} {b : Budgets}
    {root limit used : Nat} (order : Ranked g rank)
    (ok : check g rank b root limit = .accepted used) (sp a : Int) :
    Private sp used a ↔
    ∃ p n, Legal g root p ∧ Bill g b p n ∧ Private sp n a := by
  have verdict := classify order b root limit
  rw [ok] at verdict
  obtain ⟨rows, ⟨⟨p,leg,costEq⟩,upper⟩, _⟩ := verdict
  constructor
  · intro byte
    exact ⟨p,used,leg,(cost_iff rows leg).mp costEq.symm,byte⟩
  · rintro ⟨q,n,valid,bill,i,lt,eq⟩
    have le := upper q valid
    rw [← (cost_iff rows valid).mpr bill] at le
    exact ⟨i, Nat.lt_of_lt_of_le lt le, eq⟩

def down (sp : Int) (n : Nat) := (List.range n).map fun i => sp - (i + 1 : Nat)
def up (sp : Int) (n : Nat) := (List.range n).map fun (i : Nat) => sp + i
def sparse (sp : Int) (offsets : List Nat) := offsets.flatMap fun (o : Nat) => up (sp + o) 4

def bytes (e : Entry) :=
  (down e.cut e.peak ++ up e.cut e.arguments) ++ sparse e.cut e.saves

theorem mem_down (sp : Int) (n : Nat) (a : Int) :
    a ∈ down sp n ↔ Private sp n a := by
  simp only [down, List.mem_map, List.mem_range, Private]
  exact ⟨fun ⟨i,hi,h⟩ => ⟨i,hi,by omega⟩, fun ⟨i,hi,h⟩ => ⟨i,hi,by omega⟩⟩

theorem mem_up (sp : Int) (n : Nat) (a : Int) :
    a ∈ up sp n ↔ Incoming sp n a := by
  simp [up, Incoming, List.mem_map, eq_comm]

theorem mem_sparse (sp : Int) (xs : List Nat) (a : Int) :
    a ∈ sparse sp xs ↔ ∃ off ∈ xs, sp + off ≤ a ∧ a < sp + off + 4 := by
  simp [sparse, List.mem_flatMap, mem_up, incoming_range]

theorem bytes_iff (e : Entry) (a : Int) : a ∈ bytes e ↔ Required e a := by
  simp only [bytes,List.mem_append,mem_down,mem_up,mem_sparse,exactly_once,required_iff,Entry.cut]

-- These conditions follow from a well-formed calling convention.
def Declared (e : Entry) :=
  e.saves.Nodup ∧ ∀ off ∈ e.saves, off % 4 = 0 ∧ e.arguments ≤ off

private theorem no_repeat {α : Type} (xs : List α) (clean : xs.Nodup) {β : Type}
    (m : α → β) : (xs.map m).Nodup ↔ ∀ a ∈ xs, ∀ b ∈ xs, m a = m b → a = b := by
  induction xs with
  | nil => simp
  | cons x xs ih =>
    obtain ⟨first,rest⟩ := List.nodup_cons.mp clean
    rw [List.map_cons,List.nodup_cons,ih rest]
    constructor
    · rintro ⟨diff,inj⟩ a ha b hb same
      rcases List.mem_cons.mp ha with rfl | left <;> rcases List.mem_cons.mp hb with rfl | right
      · rfl
      · exact (diff (List.mem_map.mpr ⟨_,right,same.symm⟩)).elim
      · exact (diff (List.mem_map.mpr ⟨_,left,same⟩)).elim
      · exact inj _ left _ right same
    · intro inj
      constructor
      · intro seen
        obtain ⟨a,ha,same⟩ := List.mem_map.mp seen
        exact first (inj a (.tail _ ha) _ (.head _) same ▸ ha)
      · exact fun a ha b hb => inj a (.tail _ ha) b (.tail _ hb)

private theorem up_nodup (sp : Int) (n : Nat) : (up sp n).Nodup := by
  apply (no_repeat _ List.nodup_range _).mpr
  intro a _ b _ same
  omega

private theorem sparse_nodup (sp : Int) (xs : List Nat)
    (clean : xs.Nodup) (aligned : ∀ o ∈ xs, o % 4 = 0) : (sparse sp xs).Nodup := by
  induction xs with
  | nil => simp [sparse]
  | cons x xs ih =>
    obtain ⟨first,rest⟩ := List.nodup_cons.mp clean
    have ax := aligned x (.head _)
    refine List.nodup_append.mpr
      ⟨up_nodup _ _, ih rest (fun o h => aligned o (.tail _ h)), ?_⟩
    intro a left b right
    rw [mem_up, incoming_range] at left
    obtain ⟨y,member,lo,hi⟩ := (mem_sparse ..).mp right
    have ne : x ≠ y := fun eq => first (eq.symm ▸ member)
    have ay := aligned y (.tail _ member)
    omega

theorem distinct {e : Entry} (valid : Declared e) : (bytes e).Nodup := by
  refine List.nodup_append.mpr ⟨List.nodup_append.mpr
    ⟨?_,up_nodup _ _,?_⟩,sparse_nodup _ _ valid.1 (fun o h => (valid.2 o h).1),?_⟩
  · apply (no_repeat _ List.nodup_range _).mpr
    intro a _ b _ same
    omega
  · intro a left b right
    rw [mem_down, private_range] at left
    rw [mem_up, incoming_range] at right
    omega
  · intro a left b right
    rw [List.mem_append, mem_down, mem_up, exactly_once] at left
    obtain ⟨off,member,lo,hi⟩ := (mem_sparse ..).mp right
    have after := (valid.2 off member).2
    omega

structure Area where
  first : Nat
  last : Nat

abbrev Area.has (area : Area) (a : Int) :=
  0 ≤ a ∧ a < 2^32 ∧ (area.first : Int) ≤ a ∧ a ≤ area.last

-- An allocation is given by an inclusive pair. An independent byte
-- ordinal ranges from zero up to (but excluding) the number of bytes.
theorem allocation (area : Area) (ordered : area.first ≤ area.last)
    (width : area.last < 2^32) (a : Int) :
    area.has a ↔ ∃ offset : Nat, offset < area.last - area.first + 1 ∧
      a = ((area.first + offset : Nat) : Int) := by
  unfold Area.has
  constructor
  · intro inside
    exact ⟨(a - area.first).toNat, by omega, by omega⟩
  · rintro ⟨i, bound, rfl⟩
    omega

private theorem endpoints (area : Area) (lo hi : Int) (ordered : lo ≤ hi) :
    (∀ a, lo ≤ a ∧ a < hi → area.has a) ↔
    lo = hi ∨ (area.has lo ∧ area.has (hi - 1)) := by
  constructor
  · intro all
    by_cases same : lo = hi
    · exact .inl same
    · exact .inr ⟨all _ (by omega),all _ (by omega)⟩
  · unfold Area.has
    intro ends a inside
    omega

-- The endpoint at SP itself need not be allocated if there are no
-- argument bytes. A save can end at the very last 32-bit address.
theorem spans_iff (e : Entry) (area : Area) :
    (∀ a, Required e a → area.has a) ↔
      (e.peak = 0 ∨ (area.has (e.cut - e.peak) ∧ area.has (e.cut - 1))) ∧
      (e.arguments = 0 ∨ (area.has e.cut ∧ area.has (e.cut + e.arguments - 1))) ∧
      ∀ o ∈ e.saves, area.has (e.cut + o) ∧ area.has (e.cut + o + 3) := by
  have below := endpoints area (e.cut - e.peak) e.cut (by omega)
  have above := endpoints area e.cut (e.cut + e.arguments) (by omega)
  have word (o : Nat) := endpoints area (e.cut + o) (e.cut + o + 4) (by omega)
  constructor
  · intro all
    have p := below.mp fun a h => all a (.inl ((private_range ..).mpr h))
    have q := above.mp fun a h => all a (.inr (.inl ((incoming_range ..).mpr h)))
    refine ⟨p.elim (fun _ => .inl (by omega)) .inr,
      q.elim (fun _ => .inl (by omega)) .inr, ?_⟩
    intro o mem
    have ends := (word o).mp fun a h => all a ((required_iff ..).mpr (.inr ⟨o,mem,h⟩))
    unfold Area.has at *
    omega
  · rintro ⟨p,q,save⟩ a (priv | arg | ⟨o,mem,i,lt,h⟩)
    · exact below.mpr (p.elim (fun _ => .inl (by omega)) .inr) a ((private_range ..).mp priv)
    · exact above.mpr (q.elim (fun _ => .inl (by omega)) .inr) a ((incoming_range ..).mp arg)
    · have ends := save o mem
      apply (word o).mpr _ a (by omega)
      right
      rw [show e.cut + o + 4 - 1 = e.cut + o + 3 by omega]
      exact ends

-- A fixed byte is an instruction, literal or tracked word byte. The
-- protected list can meet itself and the fixed list. A physical key is
-- (space, offset), so equal offsets on separate devices do not alias.
abbrev Mapping := Int → Option (Nat × Nat)

def separate (m : Mapping) (xs ys : List Int) :=
  (xs.map m).all fun k => !(ys.map m).contains k

theorem separate_iff (m : Mapping) (xs ys : List Int) :
    separate m xs ys = true ↔ ∀ a ∈ xs, ∀ b ∈ ys, m a ≠ m b := by
  simp only [separate,List.all_eq_true,Bool.not_eq_true',List.mem_map]
  constructor
  · intro ok a left b right same
    have absent := ok _ ⟨a,left,rfl⟩
    have present := List.contains_iff_mem.mpr
      (show m a ∈ ys.map m from List.mem_map.mpr ⟨b,right,same.symm⟩)
    rw [present] at absent
    contradiction
  · rintro ok _ ⟨a,left,rfl⟩
    apply Bool.eq_false_iff.mpr
    intro present
    obtain ⟨b,right,same⟩ := List.mem_map.mp (List.contains_iff_mem.mp present)
    exact ok a left b right same.symm

def check (e : Entry) (area : Area) (m : Mapping) (fixed protectedBytes : List Int) :=
  let stack := bytes e
  let reserved := fixed ++ protectedBytes
  decide (e.sp < 2^32 ∧ 0 < e.alignment ∧ e.sp % e.alignment = 0) &&
    (stack.all fun a => decide (area.has a)) &&
    ((stack ++ reserved).map m).all Option.isSome &&
    decide (stack.map m).Nodup &&
    decide (fixed.map m).Nodup &&
    separate m stack reserved

-- State the obligations by quantified addresses. Nothing requires a
-- storage identity for a byte used in none of the three roles.
def Safe (e : Entry) (area : Area) (m : Mapping) (fixed protectedBytes : List Int) :=
  (e.sp < 2^32 ∧ 0 < e.alignment ∧ e.alignment ∣ e.sp) ∧
  (∀ x, Required e x → area.has x) ∧
  (∀ x, Required e x ∨ x ∈ fixed ∨ x ∈ protectedBytes → ∃ k, m x = some k) ∧
  (∀ x y, Required e x → Required e y → m x = m y → x = y) ∧
  (∀ x y, x ∈ fixed → y ∈ fixed → m x = m y → x = y) ∧
  ∀ x y, Required e x → y ∈ fixed ∨ y ∈ protectedBytes → m x ≠ m y

theorem safe_iff {e : Entry} (valid : Declared e) (area : Area) (m : Mapping)
    {fixed : List Int} (disjointCode : fixed.Nodup) (protectedBytes : List Int) :
    check e area m fixed protectedBytes = true ↔ Safe e area m fixed protectedBytes := by
  simp only [check, Bool.and_eq_true, decide_eq_true_eq, separate_iff,
    no_repeat _ (distinct valid), no_repeat _ disjointCode, List.all_map,
    List.all_eq_true, Function.comp_apply, Option.isSome_iff_exists, List.mem_append,
    bytes_iff, Safe, Nat.dvd_iff_mod_eq_zero]
  constructor
  · rintro ⟨⟨⟨⟨⟨align,extent⟩,mapped⟩,stack⟩,code⟩,apart⟩
    exact ⟨align,extent,mapped,fun x y hx hy => stack x hx y hy,
      fun x y hx hy => code x hx y hy,fun x y hx hy => apart x hx y hy⟩
  · rintro ⟨align,extent,mapped,stack,code,apart⟩
    exact ⟨⟨⟨⟨⟨align,extent⟩,mapped⟩,fun x hx y hy => stack x y hx hy⟩,
      fun x hx y hy => code x y hx hy⟩,fun x hx y hy => apart x y hx hy⟩

theorem empty (sp align : Nat) : bytes ⟨sp,align,0,0,[]⟩ = [] := by
  simp [bytes,down,up,sparse]

-- Changing the map only outside the inventory, including gaps between
-- sparse output words, cannot change a placement decision.
theorem outside (e : Entry) (area : Area) (m m' : Mapping) (fixed protectedBytes : List Int)
    (stable : ∀ a, Required e a ∨ a ∈ fixed ∨ a ∈ protectedBytes → m a = m' a) :
    check e area m fixed protectedBytes = check e area m' fixed protectedBytes := by
  have stack : (bytes e).map m = (bytes e).map m' :=
    List.map_congr_left fun a h => stable a (.inl ((bytes_iff ..).mp h))
  have code : fixed.map m = fixed.map m' :=
    List.map_congr_left fun a h => stable a (.inr (.inl h))
  have priv : protectedBytes.map m = protectedBytes.map m' :=
    List.map_congr_left fun a h => stable a (.inr (.inr h))
  simp only [check,separate,List.map_append,stack,code,priv]

end CallStorage
