// SPDX-License-Identifier: MIT
//! Read-only ownership of arrays returned by the Objective-C runtime.
use std::{ffi::c_void, ops::Deref, ptr::NonNull, slice};
unsafe extern "C" {
    fn free(ptr: *mut c_void);
}

pub struct MallocBuffer<T: Copy> {
    data: NonNull<T>,
    len: usize,
}
impl<T: Copy> MallocBuffer<T> {
    /// # Safety
    /// The caller transfers a unique allocation compatible with free(), containing
    /// len initialized, aligned elements valid for the entire borrow lifetime.
    pub unsafe fn new(ptr: *mut T, len: usize) -> Option<Self> {
        let data = NonNull::new(ptr)?;
        if std::alloc::Layout::array::<T>(len).is_err() {
            unsafe { free(ptr.cast()) };
            return None;
        }
        Some(Self { data, len })
    }
}
impl<T: Copy> Deref for MallocBuffer<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        // SAFETY: construction requires a live allocation through drop.
        unsafe { slice::from_raw_parts(self.data.as_ptr(), self.len) }
    }
}
impl<T: Copy> Drop for MallocBuffer<T> {
    fn drop(&mut self) {
        unsafe { free(self.data.as_ptr().cast()) }
    }
}
unsafe impl<T: Copy + Send> Send for MallocBuffer<T> {}
unsafe impl<T: Copy + Sync> Sync for MallocBuffer<T> {}

#[test]
fn copy_list_reads_c_storage_and_refuses_null() {
    unsafe extern "C" {
        fn calloc(n: usize, size: usize) -> *mut c_void;
    }
    unsafe {
        assert!(MallocBuffer::<u8>::new(std::ptr::null_mut(), 0).is_none());
        let p = calloc(3, 4).cast::<u32>();
        assert!(!p.is_null());
        p.add(1).write(42);
        let buf = MallocBuffer::new(p, 3).unwrap();
        assert_eq!(&*buf, &[0, 42, 0]);
    }
}
