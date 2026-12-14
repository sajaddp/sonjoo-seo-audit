import Std

namespace SonjooMemory

/-- Reference budget and current ceiling emitted for the Rust adapter. -/
def referenceBytes : Nat := 2147483648

/-- Infrastructure is charged once in each ledger. -/
def infrastructure : Nat := 256 * 1024 * 1024

theorem ledger_limits : infrastructure ≤ referenceBytes ∧ referenceBytes = 2 ^ 31 := by decide

inductive Arg where
  | used | boundary | bytes

structure Input where
  used : Nat
  boundary : Nat
  bytes : Nat

inductive Expr where
  | add (left right : Arg)
  | sub (left right : Arg)
  | max (left right : Arg)

/-- Evaluate the expression from which the production arithmetic is emitted. -/
def Arg.eval (input : Input) : Arg → Nat
  | .used => input.used
  | .boundary => input.boundary
  | .bytes => input.bytes

def Expr.eval (input : Input) : Expr → Nat
  | .add a b => a.eval input + b.eval input
  | .sub a b => a.eval input - b.eval input
  | .max a b => Nat.max (a.eval input) (b.eval input)

structure Guarded where
  low : Arg
  high : Arg
  result : Expr

def Guarded.eval (operation : Guarded) (input : Input) : Option Nat :=
  let low := operation.low.eval input
  let high := operation.high.eval input
  if low ≤ high ∧ input.bytes ≤ high - low then
    some (operation.result.eval input)
  else none

private def reserveOp : Guarded := ⟨.used, .boundary, .add .used .bytes⟩
private def releaseOp : Guarded := ⟨.boundary, .used, .sub .used .bytes⟩
private def effectiveOp : Expr := .max .used .boundary

def reserve (used target bytes : Nat) : Option Nat := reserveOp.eval ⟨used, target, bytes⟩
def release (used fixed bytes : Nat) : Option Nat := releaseOp.eval ⟨used, fixed, bytes⟩
def effective (used target : Nat) : Nat := effectiveOp.eval ⟨used, target, 0⟩

theorem reserve_exact (used target bytes : Nat) :
    reserve used target bytes = if used + bytes ≤ target then some (used + bytes) else none := by
  have h : (used ≤ target ∧ bytes ≤ target - used) ↔ used + bytes ≤ target := by omega
  simp [reserve, reserveOp, Guarded.eval, Expr.eval, Arg.eval, h]

/-- The two ledgers publish a pair only after both guards succeed. -/
def Guarded.pair (op : Guarded) (used boundary shared sharedBoundary bytes : Nat) :
    Option (Nat × Nat) := do
  let run ← op.eval ⟨used, boundary, bytes⟩
  let process ← op.eval ⟨shared, sharedBoundary, bytes⟩
  return (run, process)

def reservePair := reserveOp.pair
def releasePair := releaseOp.pair

theorem reserve_pair_exact (used target shared cap bytes : Nat) :
    reservePair used target shared cap bytes =
      if used + bytes ≤ target ∧ shared + bytes ≤ cap then
        some (used + bytes, shared + bytes)
      else none := by
  change (do
    let run ← reserve used target bytes
    let process ← reserve shared cap bytes
    pure (run, process)) = _
  by_cases h : used + bytes ≤ target
  · by_cases k : shared + bytes ≤ cap <;> simp [reserve_exact, h, k]
  · simp [reserve_exact, h]

theorem release_exact (used fixed bytes : Nat) :
    release used fixed bytes = if fixed + bytes ≤ used then some (used - bytes) else none := by
  have h : (fixed ≤ used ∧ bytes ≤ used - fixed) ↔ fixed + bytes ≤ used := by omega
  simp [release, releaseOp, Guarded.eval, Expr.eval, Arg.eval, h]

theorem release_pair_exact (used fixed shared sharedFixed bytes : Nat) :
    releasePair used fixed shared sharedFixed bytes =
      if fixed + bytes ≤ used ∧ sharedFixed + bytes ≤ shared then
        some (used - bytes, shared - bytes)
      else none := by
  change (do
    let run ← release used fixed bytes
    let process ← release shared sharedFixed bytes
    pure (run, process)) = _
  by_cases h : fixed + bytes ≤ used
  · by_cases k : sharedFixed + bytes ≤ shared <;> simp [release_exact, h, k]
  · simp [release_exact, h]

theorem accepted_addition_fits (h : reserve used target bytes = some result)
    (bounded : target < 2 ^ 64) : used + bytes = result ∧ result < 2 ^ 64 := by
  rw [reserve_exact] at h
  split at h
  · simp only [Option.some.injEq] at h
    constructor <;> omega
  · contradiction

/-- Each ledger has a fixed ceiling. Its admission target can change under pressure. -/
structure State (limit : Nat) where
  fixed : Nat
  used : Nat
  target : Nat
  leases : List Nat

def State.valid (s : State limit) : Prop :=
  s.used = s.fixed + s.leases.sum ∧ s.used ≤ limit ∧ s.target ≤ limit

def initial (limit fixed target : Nat) : State limit := ⟨fixed, fixed, min target limit, []⟩

theorem initial_valid (fixed target : Nat) (bounded : fixed ≤ limit) :
    (initial limit fixed target).valid := by
  simp [initial, State.valid, bounded, Nat.min_le_right]

/-- Model a rejected request as a no-op and ownership as possession of one list entry. -/
def admit (s : State limit) (bytes : Nat) : State limit :=
  match reserve s.used s.target bytes with
  | none => s
  | some next => { s with used := next, leases := bytes :: s.leases }

def retarget (s : State limit) (target : Nat) : State limit := { s with target := min target limit }

/-- A release operates on an owned entry. The prefix represents the other live owners. -/
inductive Step {limit : Nat} : State limit → State limit → Prop where
  | admit : Step s (admit s bytes)
  | retarget : Step s (retarget s target)
  | grow : s.leases = before ++ amount :: after →
      reserve s.used s.target bytes = some next →
      Step s { s with used := next, leases := before ++ (amount + bytes) :: after }
  | trim : s.leases = before ++ (kept + bytes) :: after →
      release s.used s.fixed bytes = some next →
      Step s { s with used := next, leases := before ++ kept :: after }
  | transfer : s.leases.Perm leases → Step s { s with leases := leases }
  | release : s.leases = before ++ bytes :: after →
      release s.used s.fixed bytes = some next →
      Step s { s with used := next, leases := before ++ after }

theorem admit_preserves {s : State limit} (valid : s.valid) : (admit s bytes).valid := by
  obtain ⟨accounted, used_bound, target_bound⟩ := valid
  by_cases fits : s.used + bytes ≤ s.target
  · unfold admit
    rw [reserve_exact, if_pos fits]
    change s.used + bytes = s.fixed + (bytes + s.leases.sum) ∧
      s.used + bytes ≤ limit ∧ s.target ≤ limit
    exact ⟨by omega, Nat.le_trans fits target_bound, target_bound⟩
  · simpa [admit, reserve_exact, fits] using And.intro accounted (And.intro used_bound target_bound)

private theorem sum_append (left right : List Nat) :
    (left ++ right).sum = left.sum + right.sum := by
  induction left with
  | nil => simp
  | cons _ _ ih => simp [ih, Nat.add_assoc]

theorem admitted_release_exists {s : State limit} (valid : s.valid)
    (owned : s.leases = before ++ bytes :: after) :
    release s.used s.fixed bytes = some (s.fixed + (before ++ after).sum) := by
  have accounted := valid.1
  rw [owned, sum_append, List.sum_cons] at accounted
  rw [release_exact, if_pos (by omega), sum_append]
  congr 1
  omega

/-- One owned lease occurs in each ledger. Other runs can hold unrelated leases. -/
theorem paired_release_exists {run : State runLimit} {process : State processLimit} (localValid : run.valid)
    (sharedValid : process.valid) (owned : run.leases = left ++ bytes :: right)
    (sharedOwned : process.leases = prefixList ++ bytes :: suffixList) :
    releasePair run.used run.fixed process.used process.fixed bytes =
      some (run.fixed + (left ++ right).sum, process.fixed + (prefixList ++ suffixList).sum) := by
  change (do
    let a ← release run.used run.fixed bytes
    let b ← release process.used process.fixed bytes
    pure (a, b)) = _
  rw [admitted_release_exists localValid owned, admitted_release_exists sharedValid sharedOwned]
  rfl

private theorem perm_sum {left right : List Nat} (perm : List.Perm left right) : List.sum left = List.sum right := by
  induction perm with
  | nil => rfl
  | cons _ _ ih => simp [ih]
  | swap => simp [Nat.add_comm, Nat.add_left_comm]
  | trans _ _ first second => exact first.trans second

theorem step_preserves {s : State limit} (valid : s.valid) (step : Step s next) : next.valid := by
  cases step with
  | admit => exact admit_preserves valid
  | retarget => exact ⟨valid.1, valid.2.1, Nat.min_le_right ..⟩
  | grow owned granted =>
    obtain ⟨accounted, _, bounded⟩ := valid
    rw [owned, sum_append, List.sum_cons] at accounted
    rw [reserve_exact] at granted
    split at granted
    · simp only [Option.some.injEq] at granted
      simp only [State.valid, sum_append, List.sum_cons]
      omega
    · contradiction
  | trim owned released =>
    obtain ⟨accounted, within, bounded⟩ := valid
    rw [owned, sum_append, List.sum_cons] at accounted
    rw [release_exact, if_pos (by omega), Option.some.injEq] at released
    simp only [State.valid, sum_append, List.sum_cons]
    omega
  | transfer perm => exact ⟨valid.1.trans (congrArg (s.fixed + ·) (perm_sum perm)), valid.2⟩
  | release owned released =>
    have exact_release := (Option.some.inj (released.symm.trans (admitted_release_exists valid owned)))
    refine ⟨exact_release, ?_, valid.2.2⟩
    have accounted := valid.1
    rw [owned, sum_append, List.sum_cons] at accounted
    have bound := valid.2.1
    simp only [sum_append] at exact_release
    dsimp only
    omega

theorem effective_bound {s : State limit} (valid : s.valid) :
    s.used ≤ effective s.used s.target ∧ effective s.used s.target ≤ limit := by
  exact ⟨Nat.le_max_left .., Nat.max_le.mpr valid.2⟩

theorem target_effective_iff_drained : effective used target = target ↔ used ≤ target := by
  change max used target = target ↔ used ≤ target
  omega

inductive Execution {limit : Nat} : State limit → State limit → Prop where
  | nil : Execution s s
  | more : Execution s mid → Step mid next → Execution s next

theorem execution_bound (limit fixed target : Nat) (bounded : fixed ≤ limit)
    (representable : limit < 2 ^ 64) {last : State limit}
    (execution : Execution (initial limit fixed target) last) :
    last.valid ∧ last.used ≤ effective last.used last.target ∧
      effective last.used last.target ≤ limit ∧ effective last.used last.target < 2 ^ 64 := by
  have preserved {start finish : State limit} (run : Execution start finish) :
      start.valid → finish.valid := by
    induction run with
    | nil => exact id
    | more _ step ih => exact fun valid => step_preserves (ih valid) step
  have valid := preserved execution (initial_valid fixed target bounded)
  obtain ⟨covered, within⟩ := effective_bound valid
  exact ⟨valid, covered, within, Nat.lt_of_le_of_lt within representable⟩

/-- The production reference uses the same transitions as every other budget. -/
theorem reference_execution_bound (target : Nat) {last : State referenceBytes}
    (execution : Execution (initial referenceBytes infrastructure target) last) :
    last.valid ∧ last.used ≤ effective last.used last.target ∧
      effective last.used last.target ≤ 2 ^ 31 := by
  obtain ⟨valid, covered, within, _⟩ :=
    execution_bound referenceBytes infrastructure target ledger_limits.1 (by decide) execution
  exact ⟨valid, covered, Nat.le_trans within (Nat.le_of_eq ledger_limits.2)⟩

/- The backend emits only these arithmetic functions. The subtraction in the
   guard uses short-circuit evaluation. All other subtractions saturate as Nat
   subtraction does. The successful-addition theorem supplies the u64 bound. -/
def Arg.rust : Arg → String
  | .used => "used"
  | .boundary => "boundary"
  | .bytes => "bytes"

def Expr.rust : Expr → String
  | .add a b => s!"{a.rust} + {b.rust}"
  | .sub a b => s!"{a.rust}.saturating_sub({b.rust})"
  | .max a b => s!"{a.rust}.max({b.rust})"

def Guarded.rust (operation : Guarded) (name : String) : String :=
  s!"pub(super) fn {name}(used: u64, boundary: u64, bytes: u64) -> Option<u64> " ++ "{\n" ++
  s!"    if {operation.low.rust} <= {operation.high.rust} && bytes <= {operation.high.rust} - {operation.low.rust} " ++ "{\n" ++
  s!"        Some({operation.result.rust})\n" ++
  "    } else {\n        None\n    }\n}\n"

/-- Emit both forms from the same operation. The pair uses the two inputs in
    the order of Guarded.pair, with Rust's ? implementing Option.bind. -/
def Guarded.rustLedger (op : Guarded) (name : String) : String :=
  op.rust name ++ "\n" ++
  s!"pub(super) fn {name}_pair(\n" ++
  "    used: u64,\n    boundary: u64,\n    shared: u64,\n    shared_boundary: u64,\n    bytes: u64,\n) -> Option<(u64, u64)> {\n" ++
  s!"    let run = {name}(used, boundary, bytes)?;\n" ++
  s!"    let process = {name}(shared, shared_boundary, bytes)?;\n" ++
  "    Some((run, process))\n}\n\n"

def rust : String :=
  "// Generated by proofs/AdaptiveMemory.lean. Run proofs/verify.sh after editing.\n\n" ++
  s!"pub(super) const REFERENCE_BYTES: u64 = {referenceBytes};\n" ++
  s!"pub(super) const FIXED_BYTES: u64 = {infrastructure};\n\n" ++
  reserveOp.rustLedger "reserve" ++ releaseOp.rustLedger "release" ++
  "pub(super) fn effective(used: u64, boundary: u64) -> u64 {\n" ++
  s!"    {effectiveOp.rust}\n" ++ "}\n"

#print axioms ledger_limits
#print axioms reserve_exact
#print axioms reserve_pair_exact
#print axioms release_exact
#print axioms release_pair_exact
#print axioms paired_release_exists
#print axioms initial_valid
#print axioms accepted_addition_fits
#print axioms admitted_release_exists
#print axioms step_preserves
#print axioms target_effective_iff_drained
#print axioms execution_bound
#print axioms reference_execution_bound

end SonjooMemory

def main (args : List String) : IO Unit :=
  match args with
  | [file] => IO.FS.writeFile file SonjooMemory.rust
  | _ => throw (IO.userError "Expected a Rust output path")
