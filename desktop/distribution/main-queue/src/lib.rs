// SPDX-License-Identifier: MIT
//! NODALAB's macOS adapter for the single main-queue operation used by
//! objc2-foundation 0.2.2. No third-party dispatch implementation is bundled.
use std::{
    ffi::c_void,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
};

unsafe extern "C" {
    fn nodalab_main_sync(context: *mut c_void, invoke: extern "C" fn(*mut c_void));
}

pub struct Queue(());

impl Queue {
    pub fn main() -> Self {
        Self(())
    }

    pub fn exec_sync<F: FnOnce() -> R + Send, R: Send>(&self, f: F) -> R {
        struct Call<F, R> {
            work: Option<F>,
            result: Option<std::thread::Result<R>>,
        }
        extern "C" fn invoke<F: FnOnce() -> R, R>(context: *mut c_void) {
            // SAFETY: the caller owns a live, exclusively borrowed Call until sync returns.
            let call = unsafe { &mut *context.cast::<Call<F, R>>() };
            call.result = Some(catch_unwind(AssertUnwindSafe(|| {
                (call.work.take().unwrap())()
            })));
        }
        let mut state = Call {
            work: Some(f),
            result: None,
        };
        // SAFETY: main_sync invokes exactly once, synchronously, and never stores the pointer.
        unsafe { nodalab_main_sync(std::ptr::from_mut(&mut state).cast(), invoke::<F, R>) };
        state
            .result
            .expect("main queue callback")
            .unwrap_or_else(|e| resume_unwind(e))
    }
}
