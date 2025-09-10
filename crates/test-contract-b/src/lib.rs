#![cfg_attr(target_arch = "wasm32", no_std)]
extern crate alloc;

use amadeus_types::vser;
use amadeus_wasm_abi::{api as host, helpers};

#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOC: wee_alloc::WeeAlloc = wee_alloc::WeeAlloc::INIT;

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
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

#[no_mangle]
pub extern "C" fn amadeus_call(f_ptr: u32, f_len: u32, a_ptr: u32, a_len: u32) -> i32 {
    let fname = unsafe { core::slice::from_raw_parts(f_ptr as *const u8, f_len as usize) };
    let args = unsafe { core::slice::from_raw_parts(a_ptr as *const u8, a_len as usize) };

    if fname == b"record_caller" {
        if let Some(pk) = host::caller_pk() {
            let k = helpers::ns_key(b"test", b"caller_seen");
            let _ = host::kv_put(&k, &pk);
            host::ret_set(&[]);
            return 0;
        }
        return -1;
    }

    if fname == b"write_then_trap" {
        let k = helpers::ns_key(b"test", b"prewrite");
        let v = b"1";
        let _ = host::kv_put(&k, v);
        #[cfg(target_arch = "wasm32")]
        {
            unsafe { core::arch::wasm32::unreachable() }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            panic!("trap")
        }
    }

    if fname == b"trap" {
        trap()
    }

    if fname == b"burn" {
        // args: [amount]
        let amount: u64 = if let Some((vser::V::List(xs), _)) = vser::dec(args) {
            match xs.first() {
                Some(vser::V::Int(n)) if *n >= 0 => *n as u64,
                _ => return -1,
            }
        } else {
            return -1;
        };
        // charge host gas; if rejected, trap to signal failure
        let rc = unsafe { amadeus_wasm_abi::env::gas(amount as i64) };
        if rc < 0 {
            trap()
        }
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
        // write a touch marker (should rollback if depth aborts later)
        let k = helpers::ns_key(b"test", b"depth_touch");
        let _ = host::kv_put(&k, b"1");
        // recurse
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

    -1
}
