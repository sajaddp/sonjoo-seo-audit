# Sonjoo audit memory model

## Reproduce the proof check

Install [Elan](https://lean-lang.org/install/) and run these commands from the repository root. Elan selects Lean 4.19.0 from `proofs/lean-toolchain`.

```sh
cd proofs
lean --version
lean --trust=0 SonjooMemoryBound.lean
```

Lean should exit successfully and print an axiom report for `SonjooMemory.audit_five_million` without `sorryAx`. The SHA-256 of `SonjooMemoryBound.lean` is `2ce969dcb955ba4874331f804b5f8835d436d39a4049cd8e7678b119c368673a`.

## Scope

For a modeled audit of five million pages, `SonjooMemory.audit_five_million` proves that the batched report equals the model's reference report. It also bounds the modeled Sonjoo memory at 2 GiB. The model assumes at most one live batch, at most 16 pages per batch, at most 32 MiB per worker, and the shared memory budgets defined in `SharedMemory.WithinBudget`.

The combined bound of 4 GiB additionally assumes Chromium uses at most 2 GiB. The theorem covers the Lean model under those assumptions. Measuring memory use in the production Sonjoo executable requires an independent benchmark.
