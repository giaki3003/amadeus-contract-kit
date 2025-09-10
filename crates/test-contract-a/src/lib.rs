#![cfg_attr(target_arch = "wasm32", no_std)]
extern crate alloc;
use alloc::vec::Vec;

use amadeus_types::vser;
use amadeus_wasm_abi::api as host;

#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOC: wee_alloc::WeeAlloc = wee_alloc::WeeAlloc::INIT;

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

#[no_mangle]
pub extern "C" fn amadeus_call(f_ptr: u32, f_len: u32, a_ptr: u32, a_len: u32) -> i32 {
    let fname = unsafe { core::slice::from_raw_parts(f_ptr as *const u8, f_len as usize) };
    let args = unsafe { core::slice::from_raw_parts(a_ptr as *const u8, a_len as usize) };

    if fname == b"call_record" {
        // args: [b_pk (48 bytes)]
        let xs = match vser::dec(args) {
            Some((vser::V::List(xs), _)) => xs,
            _ => return -1,
        };
        let bpk = match &xs[0] {
            vser::V::Bytes(b) if b.len() == 48 => {
                let mut a = [0u8; 48];
                a.copy_from_slice(b);
                a
            }
            _ => return -1,
        };
        let _ = host::call_contract(&bpk, "record_caller", &[]).unwrap_or_else(|| trap());
        host::ret_set(&[]);
        return 0;
    }

    if fname == b"call_write_then_trap" {
        let xs = match vser::dec(args) {
            Some((vser::V::List(xs), _)) => xs,
            _ => return -1,
        };
        let bpk = match &xs[0] {
            vser::V::Bytes(b) if b.len() == 48 => {
                let mut a = [0u8; 48];
                a.copy_from_slice(b);
                a
            }
            _ => return -1,
        };
        let _ = host::call_contract(&bpk, "write_then_trap", &[]).unwrap_or_else(|| trap());
        host::ret_set(&[]);
        return 0;
    }

    if fname == b"call_trap" {
        let xs = match vser::dec(args) {
            Some((vser::V::List(xs), _)) => xs,
            _ => return -1,
        };
        let bpk = match &xs[0] {
            vser::V::Bytes(b) if b.len() == 48 => {
                let mut a = [0u8; 48];
                a.copy_from_slice(b);
                a
            }
            _ => return -1,
        };
        let _ = host::call_contract(&bpk, "trap", &[]).unwrap_or_else(|| trap());
        host::ret_set(&[]);
        return 0;
    }

    if fname == b"call_burn" {
        // args: [b_pk (48), amount]
        let xs = match vser::dec(args) {
            Some((vser::V::List(xs), _)) => xs,
            _ => return -1,
        };
        let bpk = match &xs[0] {
            vser::V::Bytes(b) if b.len() == 48 => {
                let mut a = [0u8; 48];
                a.copy_from_slice(b);
                a
            }
            _ => return -1,
        };
        let amt = match xs[1] {
            vser::V::Int(n) if n >= 0 => n as u128,
            _ => return -1,
        };
        let mut buf = Vec::new();
        vser::enc_list(&mut buf, &[vser::V::Int(amt as i128)]);
        let _ = host::call_contract(&bpk, "burn", &buf).unwrap_or_else(|| trap());
        host::ret_set(&[]);
        return 0;
    }

    if fname == b"bounce" {
        // args: [target_pk (48), n]
        let xs = match vser::dec(args) {
            Some((vser::V::List(xs), _)) => xs,
            _ => return -1,
        };
        let target = match &xs[0] {
            vser::V::Bytes(b) if b.len() == 48 => {
                let mut a = [0u8; 48];
                a.copy_from_slice(b);
                a
            }
            _ => return -1,
        };
        let n = match xs[1] {
            vser::V::Int(n) => n,
            _ => return -1,
        };
        if n <= 0 {
            host::ret_set(&[]);
            return 0;
        }
        let mut b = Vec::new();
        vser::enc_list(
            &mut b,
            &[
                vser::V::Bytes(host::self_pk().unwrap_or([0u8; 48]).to_vec()),
                vser::V::Int(n - 1),
            ],
        );
        let _ = host::call_contract(&target, "bounce", &b).unwrap_or_else(|| trap());
        host::ret_set(&[]);
        return 0;
    }

    if fname == b"amm_add_twice" {
        // args: [amm_pk (48), ama1, b1, ama2, b2]
        let xs = match vser::dec(args) {
            Some((vser::V::List(xs), _)) => xs,
            _ => return -1,
        };
        let amm = match &xs[0] {
            vser::V::Bytes(b) if b.len() == 48 => {
                let mut a = [0u8; 48];
                a.copy_from_slice(b);
                a
            }
            _ => return -1,
        };
        let ama1 = match xs[1] {
            vser::V::Int(n) if n >= 0 => n as u128,
            _ => return -1,
        };
        let b1 = match xs[2] {
            vser::V::Int(n) if n >= 0 => n as u128,
            _ => return -1,
        };
        let ama2 = match xs[3] {
            vser::V::Int(n) if n >= 0 => n as u128,
            _ => return -1,
        };
        let b2 = match xs[4] {
            vser::V::Int(n) if n >= 0 => n as u128,
            _ => return -1,
        };
        // first add
        let mut a1 = Vec::new();
        vser::enc_list(
            &mut a1,
            &[vser::V::Int(ama1 as i128), vser::V::Int(b1 as i128)],
        );
        let _ = host::call_contract(&amm, "add_liquidity", &a1).unwrap_or_else(|| trap());
        // second add
        let mut a2 = Vec::new();
        vser::enc_list(
            &mut a2,
            &[vser::V::Int(ama2 as i128), vser::V::Int(b2 as i128)],
        );
        let _ = host::call_contract(&amm, "add_liquidity", &a2).unwrap_or_else(|| trap());
        host::ret_set(&[]);
        return 0;
    }

    -1
}
#[inline]
fn trap() -> ! {
    #[cfg(target_arch = "wasm32")]
    {
        unsafe { core::arch::wasm32::unreachable() }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        panic!("trap")
    }
}
