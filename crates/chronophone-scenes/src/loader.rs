//! Loading a scene library and calling it through its C entry points.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::Path;
use std::sync::Arc;

use chronophone_scene_abi::ffi::{Bytes, HostApi};
use chronophone_scene_abi::{ABI_VERSION, CapsuleInfo, Config, Decode, Encode, Frame};

use crate::Error;

type AbiVersionFn = unsafe extern "C" fn() -> u32;
type NewFn = unsafe extern "C" fn(*const HostApi, Bytes, *mut *mut c_void, *mut Bytes) -> i32;
type FrameFn = unsafe extern "C" fn(*mut c_void, f64, *mut Bytes) -> i32;
type FreeFn = unsafe extern "C" fn(*mut c_void);

/// A loaded scene library, shared by the workers.
pub struct Library {
    // the function pointers below are valid while the library stays loaded
    _lib: libloading::Library,
    new: NewFn,
    frame: FrameFn,
    free: FreeFn,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Library")
    }
}

impl Library {
    /// Loads `path` and checks its ABI version.
    pub fn open(path: &Path) -> Result<Arc<Self>, Error> {
        // SAFETY: loading runs the library's initialisers; scene libraries are built by
        // `chronophone build` from the SDK, which has none besides Rust's own
        let lib =
            unsafe { libloading::Library::new(path) }.map_err(|e| Error::Load(format!("{}: {e}", path.display())))?;
        // SAFETY: the symbols are looked up with the signatures `chronophone_scene::capsule!` exports
        unsafe {
            let version: libloading::Symbol<'_, AbiVersionFn> = lib
                .get(b"chronophone_abi_version\0")
                .map_err(|_| Error::Load(format!("{} n'est pas une bibliothèque de scènes", path.display())))?;
            let v = version();
            if v != ABI_VERSION {
                return Err(Error::Load(format!(
                    "bibliothèque de scènes compilée pour l'ABI {v}, Chronophone parle l'ABI {ABI_VERSION} : relancez `chronophone build`"
                )));
            }
            let symbol = |name: &[u8]| Error::Load(format!("symbole {} absent", String::from_utf8_lossy(name)));
            let new: NewFn = *lib.get(b"chronophone_new\0").map_err(|_| symbol(b"chronophone_new"))?;
            let frame: FrameFn = *lib.get(b"chronophone_frame\0").map_err(|_| symbol(b"chronophone_frame"))?;
            let free: FreeFn = *lib.get(b"chronophone_free\0").map_err(|_| symbol(b"chronophone_free"))?;
            Ok(Arc::new(Self { _lib: lib, new, frame, free }))
        }
    }
}

/// What the library may ask the studio: 2-D drawing, text measurement, logs.
pub type HostHandler = Box<dyn FnMut(&[u8]) -> Result<Vec<u8>, String>>;

struct HostState {
    handler: HostHandler,
    response: Vec<u8>,
}

extern "C" fn host_call(ctx: *mut c_void, request: Bytes, response: *mut Bytes) -> i32 {
    // SAFETY: `ctx` is the `HostState` boxed by `Instance::new`, alive as long as the instance;
    // the library calls back on the thread that called it
    let state = unsafe { &mut *ctx.cast::<HostState>() };
    // SAFETY: the library lends `request` for the duration of the call
    let req = unsafe { request.as_slice() };
    let (status, bytes) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (state.handler)(req))) {
        Ok(Ok(b)) => (0, b),
        Ok(Err(e)) => (1, e.into_bytes()),
        Err(_) => (2, b"panic in the studio's host callback".to_vec()),
    };
    state.response = bytes;
    // SAFETY: `response` is writable (the library passes a local)
    unsafe { *response = Bytes::of(&state.response) };
    status
}

/// One worker's capsule, built by the library.
pub struct Instance {
    lib: Arc<Library>,
    ptr: *mut c_void,
    // boxed so its address, given to the library, stays put
    _host: Box<HostState>,
    _api: Box<HostApi>,
    /// What the library reported when it built the capsule.
    pub info: CapsuleInfo,
}

impl Instance {
    /// Builds the capsule (setup and every scene) for `config`.
    pub fn new(lib: Arc<Library>, config: &Config, handler: HostHandler) -> Result<Self, Error> {
        let mut host = Box::new(HostState { handler, response: Vec::new() });
        let api = Box::new(HostApi {
            abi_version: ABI_VERSION,
            ctx: std::ptr::from_mut::<HostState>(&mut host).cast(),
            call: host_call,
        });
        let bytes = config.to_bytes();
        let mut ptr = std::ptr::null_mut();
        let mut out = Bytes::EMPTY;
        // SAFETY: valid pointers; `api` and `host` outlive the instance
        let status = unsafe { (lib.new)(&raw const *api, Bytes::of(&bytes), &raw mut ptr, &raw mut out) };
        // SAFETY: the library keeps `out` alive until the next call on the instance
        let answer = unsafe { out.as_slice() }.to_vec();
        if status != 0 {
            if !ptr.is_null() {
                // SAFETY: `ptr` comes from `chronophone_new`
                unsafe { (lib.free)(ptr) };
            }
            return Err(Error::Scene(String::from_utf8_lossy(&answer).into_owned()));
        }
        let info = CapsuleInfo::from_bytes(&answer).map_err(|e| Error::Scene(format!("réponse illisible : {e}")))?;
        Ok(Self { lib, ptr, _host: host, _api: api, info })
    }

    /// The frame at time `t`.
    pub fn frame(&mut self, t: f64) -> Result<Frame, Error> {
        let mut out = Bytes::EMPTY;
        // SAFETY: `ptr` comes from `chronophone_new` and is not freed
        let status = unsafe { (self.lib.frame)(self.ptr, t, &raw mut out) };
        // SAFETY: valid until the next call on the instance
        let answer = unsafe { out.as_slice() };
        if status != 0 {
            return Err(Error::Scene(String::from_utf8_lossy(answer).into_owned()));
        }
        Frame::from_bytes(answer).map_err(|e| Error::Scene(format!("image illisible : {e}")))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: `ptr` comes from `chronophone_new` and is freed once
        unsafe { (self.lib.free)(self.ptr) };
    }
}
