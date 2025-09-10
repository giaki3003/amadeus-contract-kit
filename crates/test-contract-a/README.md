# test-contract-a

Helper contract used by tests to exercise cross‑contract behavior.

- Functions:
  - `call_record(b_pk)` → calls B.record_caller
  - `call_write_then_trap(b_pk)` → calls B.write_then_trap
  - `call_trap(b_pk)` → calls B.trap
  - `call_burn(b_pk, amount)` → calls B.burn(amount)
  - `bounce(target_pk, n)` → mutual recursion test
  - `amm_add_twice(amm_pk, ama1, b1, ama2, b2)` → sequential calls

Exports `amadeus_call` and uses `amadeus-wasm-abi` host APIs.
