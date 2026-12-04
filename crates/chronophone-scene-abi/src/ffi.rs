//! The C entry points of a scene library, and the host's callback table.
//!
//! A library exports (through `chronophone_scene::capsule!`):
//!
//! - `chronophone_abi_version() -> u32`;
//! - `chronophone_new(host, config, instance, out) -> i32`: builds the capsule (setup and every
//!   scene) for one worker; `out` receives the encoded [`CapsuleInfo`](crate::CapsuleInfo), or
//!   the error message;
//! - `chronophone_frame(instance, t, out) -> i32`: poses the world at time `t`; `out` receives the
//!   encoded [`Frame`](crate::Frame), or the error message;
//! - `chronophone_free(instance)`.
//!
//! Status 0 is success. Bytes returned in `out` stay valid until the next call on the same
//! instance. A panic is caught at the boundary and reported as an error; the instance then
//! refuses further frames.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Bytes lent across the boundary.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Bytes {
    /// First byte (may dangle when `len` is 0).
    pub ptr: *const u8,
    /// Number of bytes.
    pub len: usize,
}

impl Bytes {
    /// Lends `b`.
    pub fn of(b: &[u8]) -> Self {
        Self { ptr: b.as_ptr(), len: b.len() }
    }

    /// No bytes.
    pub const EMPTY: Self = Self { ptr: std::ptr::NonNull::<u8>::dangling().as_ptr(), len: 0 };

    /// The bytes.
    ///
    /// # Safety
    /// `ptr` must point to `len` readable bytes that outlive the returned slice.
    pub unsafe fn as_slice<'a>(self) -> &'a [u8] {
        if self.len == 0 {
            return &[];
        }
        // SAFETY: guaranteed by the caller
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

/// The host's callback: `request` in, `response` out (owned by the host, valid until its next
/// call); returns 0 on success, otherwise `response` holds the error message.
pub type HostCall = extern "C" fn(ctx: *mut c_void, request: Bytes, response: *mut Bytes) -> i32;

/// What the host lends a library instance.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct HostApi {
    /// [`ABI_VERSION`](crate::ABI_VERSION) of the host.
    pub abi_version: u32,
    /// The host's context, given back to `call`.
    pub ctx: *mut c_void,
    /// The callback (2-D drawing, text measurement, logs).
    pub call: HostCall,
}

/// The host, as the library sees it.
#[derive(Debug)]
pub struct Host {
    api: HostApi,
}

// The host context is only used from the worker thread that created the instance.
// SAFETY: the host guarantees that `call` may be used from the thread that calls the library.
unsafe impl Send for Host {}

impl Host {
    /// Sends `request` and returns the response.
    pub fn call(&self, request: &[u8]) -> Result<Vec<u8>, String> {
        let mut response = Bytes::EMPTY;
        let status = (self.api.call)(self.api.ctx, Bytes::of(request), &raw mut response);
        // SAFETY: the host keeps the response alive until its next call
        let bytes = unsafe { response.as_slice() }.to_vec();
        if status == 0 { Ok(bytes) } else { Err(String::from_utf8_lossy(&bytes).into_owned()) }
    }
}

/// What a library implements for one worker's capsule.
pub trait Capsule {
    /// Encoded [`Frame`](crate::Frame) at time `t`.
    fn frame(&mut self, t: f64) -> Result<Vec<u8>, String>;
}

/// Builds a capsule from the encoded [`Config`](crate::Config): the capsule and the encoded
/// [`CapsuleInfo`](crate::CapsuleInfo).
pub type Build = fn(Host, &[u8]) -> Result<(Box<dyn Capsule>, Vec<u8>), String>;

struct Instance {
    capsule: Option<Box<dyn Capsule>>,
    out: Vec<u8>,
}

fn panic_message(e: &(dyn std::any::Any + Send)) -> String {
    let what = e
        .downcast_ref::<&str>()
        .map(ToString::to_string)
        .or_else(|| e.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panique".to_owned());
    format!("panique dans la scène : {what}")
}

/// Body of `chronophone_new`.
///
/// # Safety
/// `host` must be valid for the duration of the call, `config` must lend readable bytes,
/// `instance` and `out` must be writable.
pub unsafe fn new_entry(
    host: *const HostApi,
    config: Bytes,
    build: Build,
    instance: *mut *mut c_void,
    out: *mut Bytes,
) -> i32 {
    // SAFETY: guaranteed by the caller
    let api = unsafe { *host };
    // SAFETY: guaranteed by the caller
    let config = unsafe { config.as_slice() };
    let mut inst = Box::new(Instance { capsule: None, out: Vec::new() });
    let status = if api.abi_version == crate::ABI_VERSION {
        match catch_unwind(AssertUnwindSafe(|| build(Host { api }, config))) {
            Ok(Ok((capsule, info))) => {
                inst.capsule = Some(capsule);
                inst.out = info;
                0
            }
            Ok(Err(e)) => {
                inst.out = e.into_bytes();
                1
            }
            Err(p) => {
                inst.out = panic_message(p.as_ref()).into_bytes();
                2
            }
        }
    } else {
        inst.out = format!(
            "bibliothèque de scènes compilée pour l'ABI {}, Chronophone parle l'ABI {} : relancez `chronophone build`",
            crate::ABI_VERSION,
            api.abi_version
        )
        .into_bytes();
        3
    };
    // SAFETY: guaranteed by the caller
    unsafe {
        *out = Bytes::of(&inst.out);
        *instance = Box::into_raw(inst).cast();
    }
    status
}

/// Body of `chronophone_frame`.
///
/// # Safety
/// `instance` must come from [`new_entry`] and not be freed; `out` must be writable.
pub unsafe fn frame_entry(instance: *mut c_void, t: f64, out: *mut Bytes) -> i32 {
    // SAFETY: guaranteed by the caller
    let inst = unsafe { &mut *instance.cast::<Instance>() };
    let status = match inst.capsule.as_mut() {
        None => {
            inst.out =
                b"la capsule n'a pas pu \xc3\xaatre construite, ou a d\xc3\xa9j\xc3\xa0 \xc3\xa9chou\xc3\xa9".to_vec();
            4
        }
        Some(capsule) => match catch_unwind(AssertUnwindSafe(|| capsule.frame(t))) {
            Ok(Ok(bytes)) => {
                inst.out = bytes;
                0
            }
            Ok(Err(e)) => {
                inst.out = e.into_bytes();
                1
            }
            Err(p) => {
                inst.capsule = None;
                inst.out = panic_message(p.as_ref()).into_bytes();
                2
            }
        },
    };
    // SAFETY: guaranteed by the caller
    unsafe { *out = Bytes::of(&inst.out) };
    status
}

/// Body of `chronophone_free`.
///
/// # Safety
/// `instance` must come from [`new_entry`] and not be used afterwards.
pub unsafe fn free_entry(instance: *mut c_void) {
    if !instance.is_null() {
        // SAFETY: guaranteed by the caller
        drop(unsafe { Box::from_raw(instance.cast::<Instance>()) });
    }
}

/// Signature of `chronophone_abi_version`.
pub type AbiVersionFn = unsafe extern "C" fn() -> u32;
/// Signature of `chronophone_new`.
pub type NewFn = unsafe extern "C" fn(*const HostApi, Bytes, *mut *mut c_void, *mut Bytes) -> i32;
/// Signature of `chronophone_frame`.
pub type FrameFn = unsafe extern "C" fn(*mut c_void, f64, *mut Bytes) -> i32;
/// Signature of `chronophone_free`.
pub type FreeFn = unsafe extern "C" fn(*mut c_void);

#[cfg(test)]
mod tests {
    use super::*;

    struct Counter(u32);
    impl Capsule for Counter {
        fn frame(&mut self, t: f64) -> Result<Vec<u8>, String> {
            self.0 += 1;
            assert!(t >= 0.0, "t < 0");
            Ok(vec![self.0 as u8])
        }
    }

    extern "C" fn echo(_: *mut c_void, request: Bytes, response: *mut Bytes) -> i32 {
        // SAFETY: test host: echoes the request, which outlives the call
        unsafe { *response = request };
        0
    }

    #[allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps, reason = "the `Build` signature")]
    fn build(host: Host, config: &[u8]) -> Result<(Box<dyn Capsule>, Vec<u8>), String> {
        assert_eq!(host.call(b"ping").unwrap(), b"ping");
        Ok((Box::new(Counter(0)), config.to_vec()))
    }

    #[test]
    fn entries_build_draw_and_contain_panics() {
        let api = HostApi { abi_version: crate::ABI_VERSION, ctx: std::ptr::null_mut(), call: echo };
        let mut inst = std::ptr::null_mut();
        let mut out = Bytes::EMPTY;
        // SAFETY: valid pointers for the test's duration
        unsafe {
            assert_eq!(new_entry(&raw const api, Bytes::of(b"cfg"), build, &raw mut inst, &raw mut out), 0);
            assert_eq!(out.as_slice(), b"cfg");
            assert_eq!(frame_entry(inst, 1.0, &raw mut out), 0);
            assert_eq!(out.as_slice(), [1]);
            let hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(|_| {}));
            assert_eq!(frame_entry(inst, -1.0, &raw mut out), 2);
            std::panic::set_hook(hook);
            assert!(String::from_utf8_lossy(out.as_slice()).contains("t < 0"));
            assert_eq!(frame_entry(inst, 1.0, &raw mut out), 4);
            free_entry(inst);
        }
        let old = HostApi { abi_version: 0, ..api };
        // SAFETY: as above
        unsafe {
            assert_eq!(new_entry(&raw const old, Bytes::EMPTY, build, &raw mut inst, &raw mut out), 3);
            free_entry(inst);
        }
    }
}
