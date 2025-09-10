# test-contract-b

Target contract for cross‑contract tests.

- Functions:
  - `record_caller()` → writes caller pk under `wasm:<self>:test:caller_seen`
  - `write_then_trap()` → writes then traps (tests rollback)
  - `trap()` → explicit trap
  - `burn(amount)` → requests host gas; traps on rejection
  - `bounce(target_pk, n)` → recursion with side‑effect touch (tests depth limit rollback)

Exports `amadeus_call` and uses `amadeus-wasm-abi` host APIs.
