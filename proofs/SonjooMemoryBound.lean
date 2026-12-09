import Lean

namespace SonjooMemory

set_option autoImplicit false

/- Lists of pages, batches and report rows denote logical disk sequences.
   Memory costs count only data resident at a given instant, in MiB,
   rounded up for each charged component. -/

structure Page (Row : Type) where
  workerMiB : Nat
  evidence : List Row

def addToBatches {PageData : Type} (page : PageData)
    (batches : List (List PageData)) : List (List PageData) :=
  match batches with
  | [] => [[page]]
  | first :: rest =>
    if first.length < 16 then (page :: first) :: rest else [page] :: batches

def batchesOf {PageData : Type} (pages : List PageData) : List (List PageData) :=
  pages.foldr addToBatches []

theorem addToBatches_flatten {PageData : Type} (page : PageData)
    (batches : List (List PageData)) :
    (addToBatches page batches).flatten = page :: batches.flatten := by
  cases batches with
  | nil => rfl
  | cons first rest =>
    by_cases h : first.length < 16 <;> simp [addToBatches, h]

theorem batchesOf_flatten {PageData : Type} (pages : List PageData) :
    (batchesOf pages).flatten = pages := by
  induction pages with
  | nil => rfl
  | cons page rest ih =>
    change (addToBatches page (batchesOf rest)).flatten = page :: rest
    rw [addToBatches_flatten, ih]

theorem addToBatches_width {PageData : Type} (page : PageData)
    (batches : List (List PageData))
    (h : ∀ batch ∈ batches, batch.length ≤ 16) :
    ∀ batch ∈ addToBatches page batches, batch.length ≤ 16 := by
  intro batch hBatch
  cases batches with
  | nil =>
    simp [addToBatches] at hBatch
    subst batch
    exact (by decide : 1 ≤ 16)
  | cons first rest =>
    by_cases hFirst : first.length < 16
    · simp [addToBatches, hFirst] at hBatch
      rcases hBatch with rfl | hRest
      · simp only [List.length_cons]
        omega
      · exact h batch (List.mem_cons_of_mem _ hRest)
    · simp [addToBatches, hFirst, List.mem_cons] at hBatch
      rcases hBatch with rfl | rfl | hRest
      · exact (by decide : 1 ≤ 16)
      · exact h _ (List.mem_cons_self ..)
      · exact h batch (List.mem_cons_of_mem _ hRest)

theorem batchesOf_width {PageData : Type} (pages : List PageData) :
    ∀ batch ∈ batchesOf pages, batch.length ≤ 16 := by
  induction pages with
  | nil => simp [batchesOf]
  | cons page rest ih =>
    exact addToBatches_width page (batchesOf rest) ih

theorem mem_flatten_of_mem_batch {PageData : Type}
    {page : PageData} {batch : List PageData} {batches : List (List PageData)}
    (hPage : page ∈ batch) (hBatch : batch ∈ batches) :
    page ∈ batches.flatten := by
  induction batches with
  | nil => simp at hBatch
  | cons first rest ih =>
    simp only [List.mem_cons] at hBatch
    simp only [List.flatten_cons, List.mem_append]
    rcases hBatch with rfl | hRest
    · exact Or.inl hPage
    · exact Or.inr (ih hRest)

def workersMiB {Row : Type} : List (Page Row) → Nat
  | [] => 0
  | page :: rest => page.workerMiB + workersMiB rest

theorem workersMiB_le {Row : Type} (batch : List (Page Row))
    (hPage : ∀ page ∈ batch, page.workerMiB ≤ 32) :
    workersMiB batch ≤ 32 * batch.length := by
  induction batch with
  | nil => simp [workersMiB]
  | cons page rest ih =>
    have hHead := hPage page (List.mem_cons_self ..)
    have hTail := ih (fun p hp => hPage p (List.mem_cons_of_mem _ hp))
    simp only [workersMiB, List.length_cons]
    omega

structure SharedMemory where
  globalMiB : Nat
  databaseMiB : Nat
  ioMiB : Nat
  runtimeMiB : Nat

def SharedMemory.WithinBudget (m : SharedMemory) : Prop :=
  m.globalMiB ≤ 384 ∧ m.databaseMiB ≤ 256 ∧
  m.ioMiB ≤ 128 ∧ m.runtimeMiB ≤ 768

def sonjooMiB {Row : Type} (batch : List (Page Row)) (m : SharedMemory) : Nat :=
  workersMiB batch + m.globalMiB + m.databaseMiB + m.ioMiB + m.runtimeMiB

theorem peak_le {Row : Type} (batch : List (Page Row))
    (hWidth : batch.length ≤ 16)
    (hPage : ∀ page ∈ batch, page.workerMiB ≤ 32)
    (m : SharedMemory) (hShared : m.WithinBudget) (browserMiB : Nat)
    (hBrowser : browserMiB ≤ 2048) :
    sonjooMiB batch m ≤ 2048 ∧ sonjooMiB batch m + browserMiB ≤ 4096 := by
  have hWorkers := workersMiB_le batch hPage
  rcases hShared with ⟨hGlobal, hDatabase, hIO, hRuntime⟩
  unfold sonjooMiB
  omega

/- A rule folds its disk-backed state over all pages and emits its report rows.
   The workspace consumed by its implementation belongs to SharedMemory.globalMiB. -/
structure GlobalRule (Row State : Type) where
  initial : State
  step : State → Page Row → State
  finish : State → List Row

def foldBatches {Row State : Type} (step : State → Page Row → State)
    (state : State) : List (List (Page Row)) → State
  | [] => state
  | batch :: rest => foldBatches step (batch.foldl step state) rest

theorem foldBatches_eq {Row State : Type} (step : State → Page Row → State)
    (batches : List (List (Page Row))) (state : State) :
    foldBatches step state batches = batches.flatten.foldl step state := by
  induction batches generalizing state with
  | nil => rfl
  | cons batch rest ih =>
    simp only [foldBatches, List.flatten_cons, List.foldl_append]
    exact ih _

def pageRows {Row : Type} (pages : List (Page Row)) : List Row :=
  pages.flatMap Page.evidence

def emitPageRows {Row : Type} : List (List (Page Row)) → List Row
  | [] => []
  | batch :: rest => pageRows batch ++ emitPageRows rest

theorem emitPageRows_eq {Row : Type} (batches : List (List (Page Row))) :
    emitPageRows batches = pageRows batches.flatten := by
  induction batches with
  | nil => rfl
  | cons batch rest ih =>
    simp [emitPageRows, ih, pageRows, List.flatMap_append]

def report {Row State : Type} (rule : GlobalRule Row State)
    (batches : List (List (Page Row))) : List Row × List Row :=
  (emitPageRows batches, rule.finish (foldBatches rule.step rule.initial batches))

def referenceReport {Row State : Type} (rule : GlobalRule Row State)
    (pages : List (Page Row)) : List Row × List Row :=
  (pageRows pages, rule.finish (pages.foldl rule.step rule.initial))

theorem report_eq {Row State : Type} (rule : GlobalRule Row State)
    (pages : List (Page Row)) :
    report rule (batchesOf pages) = referenceReport rule pages := by
  simp only [report, referenceReport, emitPageRows_eq, foldBatches_eq,
    batchesOf_flatten]

/- At most one batch may have live workers or retained worker buffers.
   The charged workers can be any sublist of that batch, or empty.
   Shared and browser usage can vary independently at every instant. -/
def AllSnapshotsFit {Row : Type} (pages : List (Page Row)) : Prop :=
  ∀ (activeBatch : List (Page Row)),
    (activeBatch = [] ∨
      ∃ plannedBatch ∈ batchesOf pages, activeBatch.Sublist plannedBatch) →
    ∀ (shared : SharedMemory), shared.WithinBudget →
    ∀ (browserMiB : Nat), browserMiB ≤ 2048 →
    sonjooMiB activeBatch shared ≤ 2048 ∧
    sonjooMiB activeBatch shared + browserMiB ≤ 4096

theorem allSnapshotsFit {Row : Type} (pages : List (Page Row))
    (hPage : ∀ page ∈ pages, page.workerMiB ≤ 32) :
    AllSnapshotsFit pages := by
  intro batch hBatch shared hShared browser hBrowser
  rcases hBatch with rfl | ⟨planned, hPlanned, hSublist⟩
  · exact peak_le [] (Nat.zero_le _) (by simp) shared hShared browser hBrowser
  · have hWorker : ∀ page ∈ batch, page.workerMiB ≤ 32 := by
      intro page hMem
      apply hPage page
      rw [← batchesOf_flatten pages]
      exact mem_flatten_of_mem_batch (hSublist.subset hMem) hPlanned
    have hWidth := Nat.le_trans hSublist.length_le (batchesOf_width pages planned hPlanned)
    exact peak_le batch hWidth hWorker shared hShared browser hBrowser

theorem audit_five_million {Row State : Type} (rule : GlobalRule Row State)
    (pages : List (Page Row)) (hCount : pages.length = 5_000_000)
    (hPage : ∀ page ∈ pages, page.workerMiB ≤ 32) :
    (batchesOf pages).flatten.length = 5_000_000 ∧
    report rule (batchesOf pages) = referenceReport rule pages ∧
    AllSnapshotsFit pages := by
  exact ⟨by rw [batchesOf_flatten, hCount], report_eq rule pages,
    allSnapshotsFit pages hPage⟩

end SonjooMemory

#print axioms SonjooMemory.audit_five_million
