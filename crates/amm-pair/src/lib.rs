#![cfg_attr(target_arch = "wasm32", no_std)]
#![cfg_attr(not(target_arch = "wasm32"), allow(unused_unsafe))]
extern crate alloc;
use alloc::vec::Vec;

use amadeus_types::vser;
use amadeus_wasm_abi::{api as host, builtin, helpers};

mod keys {
    use super::helpers;
    #[cfg(target_arch = "wasm32")]
    use alloc::vec::Vec;

    #[inline]
    pub fn symbol_b() -> Vec<u8> {
        helpers::ns_key(b"amm", b"symbol_b")
    }

    #[inline]
    pub fn reserves() -> Vec<u8> {
        helpers::ns_key(b"amm", b"reserves")
    }

    #[inline]
    pub fn lp_total() -> Vec<u8> {
        helpers::ns_key(b"amm", b"lp_total")
    }

    #[inline]
    pub fn lp_user(pk: &[u8; 48]) -> Vec<u8> {
        helpers::ns_key_with_pk(b"amm", b"lp", pk)
    }
}

#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOC: wee_alloc::WeeAlloc = wee_alloc::WeeAlloc::INIT;

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

// --- KV Helpers (binary keyspace) ---
// Remove ad-hoc string building; use keys::* instead.

fn put_u128(key: &[u8], x: u128) {
    let bytes = x.to_le_bytes();
    let _ = host::kv_put(key, &bytes);
}
fn get_u128(key: &[u8]) -> u128 {
    let v = host::kv_get(key).unwrap_or_default();
    if v.len() >= 16 {
        let mut a = [0u8; 16];
        a.copy_from_slice(&v[..16]);
        u128::from_le_bytes(a)
    } else {
        0
    }
}
fn get_u128_pair(key: &[u8]) -> (u128, u128) {
    let v = host::kv_get(key).unwrap_or_default();
    if v.len() >= 32 {
        let mut a = [0u8; 16];
        let mut b = [0u8; 16];
        a.copy_from_slice(&v[..16]);
        b.copy_from_slice(&v[16..32]);
        (u128::from_le_bytes(a), u128::from_le_bytes(b))
    } else {
        (0, 0)
    }
}
fn put_u128_pair(key: &[u8], a: u128, b: u128) {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(&a.to_le_bytes());
    bytes[16..].copy_from_slice(&b.to_le_bytes());
    let _ = host::kv_put(key, &bytes);
}

fn isqrt(n: u128) -> u128 {
    if n == 0 {
        return 0;
    }
    let mut x0 = n;
    let mut x1 = (x0 + n / x0) / 2;
    while x1 < x0 {
        x0 = x1;
        x1 = (x0 + n / x0) / 2;
    }
    x0
}
fn mul_div(a: u128, b: u128, den: u128) -> u128 {
    if den == 0 {
        u128::MAX
    } else {
        a.saturating_mul(b) / den
    }
}

// --- Entrypoint ---
#[no_mangle]
pub extern "C" fn amadeus_call(f_ptr: u32, f_len: u32, a_ptr: u32, a_len: u32) -> i32 {
    let fname = unsafe { core::slice::from_raw_parts(f_ptr as *const u8, f_len as usize) };
    let args = unsafe { core::slice::from_raw_parts(a_ptr as *const u8, a_len as usize) };

    if fname == b"init" {
        // args: [symbol_b]
        if let Some((vser::V::List(xs), _)) = vser::dec(args) {
            if let Some(vser::V::Bytes(sym_b)) = xs.first() {
                // symbol_b
                let k = keys::symbol_b();
                let _ = host::kv_put(&k, sym_b);
                // zero reserves and lp_total
                let kre = keys::reserves();
                put_u128_pair(&kre, 0, 0);
                put_u128(&keys::lp_total(), 0);
                host::ret_set(&[]);
                return 0;
            }
        }
        return -1;
    }

    if fname == b"add_liquidity" {
        // args: [amount_ama, amount_b]
        let (a_ama, a_b) = if let Some((vser::V::List(xs), _)) = vser::dec(args) {
            if xs.len() >= 2 {
                let a = match xs[0] {
                    vser::V::Int(n) if n >= 0 => n as u128,
                    _ => return -1,
                };
                let b = match xs[1] {
                    vser::V::Int(n) if n >= 0 => n as u128,
                    _ => return -1,
                };
                (a, b)
            } else {
                return -1;
            }
        } else {
            return -1;
        };

        // transfers: caller -> self
        let _ = builtin::transfer_from_caller_to_self("AMA", a_ama);
        let sym_b_vec = host::kv_get(&keys::symbol_b()).unwrap_or_else(|| b"TKN".to_vec());
        let sym_b_str = core::str::from_utf8(&sym_b_vec).unwrap_or("TKN");
        let _ = builtin::transfer_from_caller_to_self(sym_b_str, a_b);

        // update reserves and LP
        let kre = keys::reserves();
        let (r_ama, r_b) = get_u128_pair(&kre);
        let lp_total = get_u128(&keys::lp_total());
        let minted = if lp_total == 0 {
            isqrt(a_ama.saturating_mul(a_b))
        } else {
            let x = mul_div(a_ama, lp_total, r_ama.max(1));
            let y = mul_div(a_b, lp_total, r_b.max(1));
            if x < y {
                x
            } else {
                y
            }
        };
        put_u128_pair(&kre, r_ama.saturating_add(a_ama), r_b.saturating_add(a_b));
        put_u128(&keys::lp_total(), lp_total.saturating_add(minted));

        // update caller LP balance
        let cpk = host::caller_pk().unwrap_or([0u8; 48]);
        let klpu = keys::lp_user(&cpk);
        let cur = get_u128(&klpu);
        put_u128(&klpu, cur.saturating_add(minted));

        let mut ret = Vec::new();
        vser::enc_list(&mut ret, &[vser::V::Int(minted as i128)]);
        host::ret_set(&ret);
        return 0;
    }

    if fname == b"swap_exact_in" {
        // args: [amount_in, direction]
        let (amount_in, dir_owned): (u128, Vec<u8>) =
            if let Some((vser::V::List(xs), _)) = vser::dec(args) {
                if xs.len() >= 2 {
                    let a = match xs[0] {
                        vser::V::Int(n) if n >= 0 => n as u128,
                        _ => return -1,
                    };
                    let d = match &xs[1] {
                        vser::V::Bytes(b) => b.clone(),
                        _ => return -1,
                    };
                    (a, d)
                } else {
                    return -1;
                }
            } else {
                return -1;
            };
        let dir = dir_owned.as_slice();

        // Load symbol_b and reserves
        let sym_b_vec = host::kv_get(&keys::symbol_b()).unwrap_or_else(|| b"TKN".to_vec());
        let sym_b_str = core::str::from_utf8(&sym_b_vec).unwrap_or("TKN");
        let kre = keys::reserves();
        let (mut r_ama, mut r_b) = get_u128_pair(&kre);

        let cpk = host::caller_pk().unwrap_or([0u8; 48]);

        let ain = mul_div(
            amount_in,
            amadeus_types::constants::AMM_FEE_DEN - amadeus_types::constants::AMM_FEE_BPS,
            amadeus_types::constants::AMM_FEE_DEN,
        );

        let out: u128;
        if dir == b"AMA\xE2\x86\x92TKN" {
            // caller -> self (AMA)
            let _ = builtin::transfer_from_caller_to_self("AMA", amount_in);
            // compute
            out = mul_div(ain, r_b, r_ama.saturating_add(ain));
            // self -> caller (TKN)
            let _ = builtin::transfer_from_self_to(sym_b_str, &cpk, out);
            // update reserves
            r_ama = r_ama.saturating_add(amount_in);
            r_b = r_b.saturating_sub(out);
        } else if dir == b"TKN\xE2\x86\x92AMA" {
            // caller -> self (TKN)
            let _ = builtin::transfer_from_caller_to_self(sym_b_str, amount_in);
            // compute
            out = mul_div(ain, r_ama, r_b.saturating_add(ain));
            // self -> caller (AMA)
            let _ = builtin::transfer_from_self_to("AMA", &cpk, out);
            r_b = r_b.saturating_add(amount_in);
            r_ama = r_ama.saturating_sub(out);
        } else {
            return -1;
        }

        // persist reserves
        put_u128_pair(&kre, r_ama, r_b);
        let mut ret = Vec::new();
        vser::enc_list(&mut ret, &[vser::V::Int(out as i128)]);
        host::ret_set(&ret);
        return 0;
    }

    if fname == b"remove_liquidity" {
        // args: [lp_amount]
        let lp_amt = if let Some((vser::V::List(xs), _)) = vser::dec(args) {
            match xs.first() {
                Some(vser::V::Int(n)) if *n >= 0 => *n as u128,
                _ => return -1,
            }
        } else {
            return -1;
        };
        let kre = keys::reserves();
        let (r_ama, r_b) = get_u128_pair(&kre);
        let lp_total = get_u128(&keys::lp_total());
        if lp_total == 0 || lp_amt == 0 || lp_amt > lp_total {
            return -1;
        }
        let out_ama = mul_div(r_ama, lp_amt, lp_total);
        let out_b = mul_div(r_b, lp_amt, lp_total);
        put_u128(&keys::lp_total(), lp_total - lp_amt);
        // caller LP balance
        let cpk = host::caller_pk().unwrap_or([0u8; 48]);
        let klpu = keys::lp_user(&cpk);
        let cur = get_u128(&klpu);
        if cur < lp_amt {
            return -1;
        }
        put_u128(&klpu, cur - lp_amt);
        // update reserves
        put_u128_pair(
            &kre,
            r_ama.saturating_sub(out_ama),
            r_b.saturating_sub(out_b),
        );
        // transfer to caller
        let sym_b_vec = host::kv_get(&keys::symbol_b()).unwrap_or_else(|| b"TKN".to_vec());
        let sym_b_str = core::str::from_utf8(&sym_b_vec).unwrap_or("TKN");
        let _ = builtin::transfer_from_self_to(sym_b_str, &cpk, out_b);
        let _ = builtin::transfer_from_self_to("AMA", &cpk, out_ama);
        let mut ret = Vec::new();
        vser::enc_list(
            &mut ret,
            &[vser::V::Int(out_ama as i128), vser::V::Int(out_b as i128)],
        );
        host::ret_set(&ret);
        return 0;
    }

    -1
}
