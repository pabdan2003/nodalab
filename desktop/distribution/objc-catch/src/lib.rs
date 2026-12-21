// SPDX-License-Identifier: MIT
//! Synchronous exception boundary for the Objective-C calls used by Metal.
use std::ffi::c_void;

unsafe extern "C-unwind" {
    fn nodalab_objc_boundary(
        state: *mut c_void,
        call: extern "C-unwind" fn(*mut c_void),
    ) -> *mut c_void;
}

/// # Safety
/// The closure must permit foreign unwinding. On failure the caller must
/// release the returned Objective-C object exactly once.
pub unsafe fn r#try<F: FnOnce() -> R, R>(work: F) -> Result<R, *mut c_void> {
    struct State<F, R>(Option<F>, Option<R>);
    extern "C-unwind" fn run<F: FnOnce() -> R, R>(state: *mut c_void) {
        // SAFETY: the native boundary invokes once within the exclusive borrow.
        let state = unsafe { &mut *state.cast::<State<F, R>>() };
        state.1 = Some(state.0.take().unwrap()());
    }
    let mut state = State(Some(work), None::<R>);
    let error =
        unsafe { nodalab_objc_boundary(std::ptr::from_mut(&mut state).cast(), run::<F, R>) };
    if error.is_null() {
        Ok(state.1.unwrap())
    } else {
        Err(error)
    }
}

#[test]
fn objc_boundary_owns_the_thrown_object_and_returns_success_values() {
    #[link(name = "objc")]
    unsafe extern "C-unwind" {
        fn objc_getClass(name: *const std::ffi::c_char) -> *mut c_void;
        fn objc_exception_throw(object: *mut c_void) -> !;
        fn objc_release(object: *mut c_void);
    }
    unsafe {
        let input = String::from("Metal");
        assert_eq!(r#try(|| input).unwrap(), "Metal");
        let object = objc_getClass(c"NSObject".as_ptr());
        assert!(!object.is_null());
        let thrown = r#try::<_, ()>(|| objc_exception_throw(object)).unwrap_err();
        assert_eq!(thrown, object);
        objc_release(thrown);
    }
}
