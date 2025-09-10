#![cfg_attr(target_arch = "wasm32", no_std)]

// Always link alloc; used in both wasm (no_std) and host/test helpers.
extern crate alloc;
// module-specific alloc imports are declared where needed

/// Contract-side raw env imports. The host is implemented by the executor.
#[allow(improper_ctypes)]
pub mod env {
    extern "C" {
        pub fn kv_get(k_ptr: *const u8, k_len: u32) -> i32;
        pub fn kv_put(k_ptr: *const u8, k_len: u32, v_ptr: *const u8, v_len: u32) -> i32;
        pub fn kv_del(k_ptr: *const u8, k_len: u32) -> i32;
        pub fn scan_prefix(p_ptr: *const u8, p_len: u32, limit: u32) -> i32;
        pub fn call_builtin(op: u32, in_ptr: *const u8, in_len: u32) -> i32;
        pub fn call_contract(
            pk_ptr: *const u8,
            f_ptr: *const u8,
            f_len: u32,
            a_ptr: *const u8,
            a_len: u32,
        ) -> i32;
        pub fn read_buf(out_ptr: *mut u8, max_len: u32) -> u32; // returns actual size
        pub fn scratch_len() -> u32; // size of host scratch buffer
        pub fn ret_set(ptr: *const u8, len: u32) -> i32; // set host return scratch
        pub fn gas(amount: i64) -> i32;
        pub fn log(ptr: *const u8, len: u32);
        pub fn caller_pk(out_ptr: *mut u8) -> i32; // 48 bytes
        pub fn origin_pk(out_ptr: *mut u8) -> i32; // 48 bytes (alias of tx signer)
        pub fn self_pk(out_ptr: *mut u8) -> i32; // 48 bytes
                                                 // Entry/Tx context helpers (optional, for mapenv parity)
        pub fn entry_height() -> i64;
        pub fn entry_epoch() -> i64;
        pub fn entry_prev_hash(out_ptr: *mut u8) -> i32; // 32 bytes
        pub fn entry_slot() -> i64;
        pub fn entry_prev_slot() -> i64;
        pub fn entry_signer(out_ptr: *mut u8) -> i32; // 48 bytes
        pub fn tx_index() -> i32;
        pub fn tx_nonce() -> i64; // -1 if absent
        pub fn attached_funds(
            sym_ptr: *mut u8,
            sym_cap: u32,
            amt_ptr: *mut u8,
            amt_cap: u32,
        ) -> i32; // returns 0/1
    }
}

/// Safe wrappers (skeletons) around the raw env.
pub mod api {
    use super::env;
    #[cfg(target_arch = "wasm32")]
    use alloc::{string::String, string::ToString, vec, vec::Vec};

    pub fn kv_get(key: &[u8]) -> Option<Vec<u8>> {
        let rc = unsafe { env::kv_get(key.as_ptr(), key.len() as u32) };
        if rc < 0 {
            return None;
        }
        if rc == 0 {
            return None;
        } // missing
        let sz = unsafe { env::scratch_len() } as usize;
        let mut buf = vec![0u8; sz];
        let sz = unsafe { env::read_buf(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        buf.truncate(sz);
        Some(buf) // present, even if empty
    }

    pub fn kv_put(key: &[u8], val: &[u8]) -> i32 {
        unsafe {
            env::kv_put(
                key.as_ptr(),
                key.len() as u32,
                val.as_ptr(),
                val.len() as u32,
            )
        }
    }

    pub fn kv_del(key: &[u8]) -> i32 {
        unsafe { env::kv_del(key.as_ptr(), key.len() as u32) }
    }

    pub fn scan_prefix(prefix: &[u8], limit: u32) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
        let rc = unsafe { env::scan_prefix(prefix.as_ptr(), prefix.len() as u32, limit) };
        if rc < 0 {
            return None;
        }
        // Expect host to pack results into scratch; wire format not defined yet.
        let sz = unsafe { env::scratch_len() } as usize;
        let mut buf = vec![0u8; sz];
        let sz = unsafe { env::read_buf(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        buf.truncate(sz);
        // Placeholder: no decode
        Some(Vec::new())
    }

    pub fn call_builtin(op: u32, input: &[u8]) -> Option<Vec<u8>> {
        let rc = unsafe { env::call_builtin(op, input.as_ptr(), input.len() as u32) };
        if rc < 0 {
            return None;
        }
        let sz = unsafe { env::scratch_len() } as usize;
        let mut buf = vec![0u8; sz];
        let sz = unsafe { env::read_buf(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        buf.truncate(sz);
        Some(buf)
    }

    pub fn call_contract(pk: &[u8; 48], func: &str, args: &[u8]) -> Option<Vec<u8>> {
        let rc = unsafe {
            env::call_contract(
                pk.as_ptr(),
                func.as_ptr(),
                func.len() as u32,
                args.as_ptr(),
                args.len() as u32,
            )
        };
        if rc < 0 {
            return None;
        }
        let sz = unsafe { env::scratch_len() } as usize;
        let mut buf = vec![0u8; sz];
        let sz = unsafe { env::read_buf(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        buf.truncate(sz);
        Some(buf)
    }

    pub fn ret_set(bytes: &[u8]) -> bool {
        (unsafe { env::ret_set(bytes.as_ptr(), bytes.len() as u32) }) >= 0
    }

    pub fn self_pk() -> Option<[u8; 48]> {
        let mut out = [0u8; 48];
        let rc = unsafe { env::self_pk(out.as_mut_ptr()) };
        if rc < 0 {
            None
        } else {
            Some(out)
        }
    }

    pub fn caller_pk() -> Option<[u8; 48]> {
        let mut out = [0u8; 48];
        let rc = unsafe { env::caller_pk(out.as_mut_ptr()) };
        if rc < 0 {
            None
        } else {
            Some(out)
        }
    }

    pub fn attached_funds() -> Option<(String, Vec<u8>)> {
        let mut sym = vec![0u8; 16];
        let mut amt = vec![0u8; 40];
        let rc = unsafe {
            env::attached_funds(
                sym.as_mut_ptr(),
                sym.len() as u32,
                amt.as_mut_ptr(),
                amt.len() as u32,
            )
        };
        if rc <= 0 {
            return None;
        }
        let sym_len = sym.iter().position(|&b| b == 0).unwrap_or(sym.len());
        sym.truncate(sym_len);
        Some((String::from_utf8_lossy(&sym).to_string(), amt))
    }

    // Additional context helpers (mapenv parity)
    pub fn origin_pk() -> Option<[u8; 48]> {
        let mut out = [0u8; 48];
        let rc = unsafe { env::origin_pk(out.as_mut_ptr()) };
        if rc < 0 {
            None
        } else {
            Some(out)
        }
    }
    pub fn entry_height() -> i64 {
        unsafe { env::entry_height() }
    }
    pub fn entry_epoch() -> i64 {
        unsafe { env::entry_epoch() }
    }
    pub fn entry_prev_hash() -> Option<[u8; 32]> {
        let mut out = [0u8; 32];
        let rc = unsafe { env::entry_prev_hash(out.as_mut_ptr()) };
        if rc < 0 {
            None
        } else {
            Some(out)
        }
    }
    pub fn entry_slot() -> i64 {
        unsafe { env::entry_slot() }
    }
    pub fn entry_prev_slot() -> i64 {
        unsafe { env::entry_prev_slot() }
    }
    pub fn entry_signer() -> Option<[u8; 48]> {
        let mut out = [0u8; 48];
        let rc = unsafe { env::entry_signer(out.as_mut_ptr()) };
        if rc < 0 {
            None
        } else {
            Some(out)
        }
    }
    pub fn tx_index() -> i32 {
        unsafe { env::tx_index() }
    }
    pub fn tx_nonce() -> Option<u64> {
        let n = unsafe { env::tx_nonce() };
        if n < 0 {
            None
        } else {
            Some(n as u64)
        }
    }
}

/// Contract-side helpers to call built-ins using VanillaSer encoding.
pub mod builtin {
    use crate::api as host;
    #[cfg(target_arch = "wasm32")]
    use alloc::{vec, vec::Vec};
    use amadeus_types::vser;

    pub const COIN_XFER_CALLER_TO_SELF: u32 = 0;
    pub const COIN_XFER_SELF_TO: u32 = 1;
    pub const COIN_BALANCE_OF: u32 = 2;
    pub const CONTRACT_DEPLOY: u32 = 3;

    pub fn transfer_from_caller_to_self(symbol: &str, amount: u128) -> bool {
        let mut buf = Vec::with_capacity(64);
        let items = vec![
            vser::V::Bytes(symbol.as_bytes().to_vec()),
            vser::V::Int(amount as i128),
        ];
        vser::enc_list(&mut buf, &items);
        host::call_builtin(COIN_XFER_CALLER_TO_SELF, &buf).is_some()
    }

    pub fn transfer_from_self_to(symbol: &str, to: &[u8; 48], amount: u128) -> bool {
        let mut buf = Vec::with_capacity(64);
        let items = vec![
            vser::V::Bytes(symbol.as_bytes().to_vec()),
            vser::V::Bytes(to.to_vec()),
            vser::V::Int(amount as i128),
        ];
        vser::enc_list(&mut buf, &items);
        host::call_builtin(COIN_XFER_SELF_TO, &buf).is_some()
    }

    pub fn balance_of(pk: &[u8; 48], symbol: &str) -> Option<u128> {
        let mut buf = Vec::with_capacity(64);
        let items = vec![
            vser::V::Bytes(pk.to_vec()),
            vser::V::Bytes(symbol.as_bytes().to_vec()),
        ];
        vser::enc_list(&mut buf, &items);
        let bytes = host::call_builtin(COIN_BALANCE_OF, &buf)?;
        amadeus_types::ascii_amount::decode(&bytes)
    }

    pub fn contract_deploy(wasm: &[u8]) -> bool {
        let mut buf = Vec::with_capacity(8 + wasm.len());
        let items = vec![vser::V::Bytes(wasm.to_vec())];
        vser::enc_list(&mut buf, &items);
        host::call_builtin(CONTRACT_DEPLOY, &buf).is_some()
    }
}

/// Small helpers for common key patterns in contracts.
pub mod helpers {
    use crate::api as host;
    use alloc::vec::Vec;

    /// Prefix for this contract's own keyspace: b"wasm:" ++ self_pk_bytes ++ b":"
    pub fn wasm_self_prefix() -> Vec<u8> {
        let pk = host::self_pk().unwrap_or([0u8; 48]);
        let mut k = Vec::with_capacity(5 + 48 + 1);
        k.extend_from_slice(b"wasm:");
        k.extend_from_slice(&pk);
        k.push(b':');
        k
    }

    /// `wasm_self_prefix()` with a namespace, e.g., b"amm" → b"wasm:<pk>:amm:"
    pub fn wasm_ns_prefix(ns: &[u8]) -> Vec<u8> {
        let mut k = wasm_self_prefix();
        k.extend_from_slice(ns);
        k.push(b':');
        k
    }

    /// Full key under a namespace: `wasm:<pk>:<ns>:<key>`
    pub fn ns_key(ns: &[u8], key: &[u8]) -> Vec<u8> {
        let mut k = wasm_ns_prefix(ns);
        k.extend_from_slice(key);
        k
    }

    /// Full key with a trailing account: `wasm:<pk>:<ns>:<label>:<account_pk>`
    pub fn ns_key_with_pk(ns: &[u8], label: &[u8], account_pk: &[u8; 48]) -> Vec<u8> {
        let mut k = wasm_ns_prefix(ns);
        k.extend_from_slice(label);
        k.push(b':');
        k.extend_from_slice(account_pk);
        k
    }
}

// Host-friendly variants that don't rely on env::self_pk; usable in tests or off-chain tooling.
pub mod host_helpers {
    use alloc::vec::Vec;

    pub fn wasm_prefix_for(self_pk: &[u8; 48]) -> Vec<u8> {
        let mut k = Vec::with_capacity(5 + 48 + 1);
        k.extend_from_slice(b"wasm:");
        k.extend_from_slice(self_pk);
        k.push(b':');
        k
    }
    pub fn wasm_ns_prefix_for(self_pk: &[u8; 48], ns: &[u8]) -> Vec<u8> {
        let mut k = wasm_prefix_for(self_pk);
        k.extend_from_slice(ns);
        k.push(b':');
        k
    }
    pub fn ns_key_for(self_pk: &[u8; 48], ns: &[u8], key: &[u8]) -> Vec<u8> {
        let mut k = wasm_ns_prefix_for(self_pk, ns);
        k.extend_from_slice(key);
        k
    }
    pub fn ns_key_with_pk_for(
        self_pk: &[u8; 48],
        ns: &[u8],
        label: &[u8],
        account_pk: &[u8; 48],
    ) -> Vec<u8> {
        let mut k = wasm_ns_prefix_for(self_pk, ns);
        k.extend_from_slice(label);
        k.push(b':');
        k.extend_from_slice(account_pk);
        k
    }
}
