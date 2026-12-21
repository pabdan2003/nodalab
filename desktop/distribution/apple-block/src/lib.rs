// SPDX-License-Identifier: MIT
//! The two callback signatures instantiated by Metal and wgpu-hal. block2
//! handles the Apple ABI, heap allocation, copying and disposal of captures.
use std::{ffi::c_void, ops::Deref};

pub trait Signature<R> {
    type Callback: ?Sized;
}
impl Signature<()> for () {
    type Callback = dyn Fn();
}
impl<T> Signature<()> for (&T,) {
    type Callback = dyn Fn(*mut c_void);
}
impl<T> Signature<()> for (&T, u64) {
    type Callback = dyn Fn(*mut c_void, u64);
}
impl<T> Signature<()> for (*const T, u64) {
    type Callback = dyn Fn(*const c_void, u64);
}

#[repr(transparent)]
pub struct Block<A, R>([u8; 0], std::marker::PhantomData<(A, R)>);
#[repr(transparent)]
pub struct RcBlock<A: Signature<R>, R>(block2::RcBlock<A::Callback>);
impl<A: Signature<R>, R> Deref for RcBlock<A, R> {
    type Target = Block<A, R>;
    fn deref(&self) -> &Self::Target {
        // SAFETY: opaque pointer view only, never read by Rust.
        unsafe { &*std::ptr::from_ref(&*self.0).cast::<Block<A, R>>() }
    }
}

pub struct ConcreteBlock<A: Signature<()>>(RcBlock<A, ()>);
pub trait Handler<A: Signature<()>> {
    fn allocate(self) -> RcBlock<A, ()>;
}
impl<F: Fn() + Send + Sync + 'static> Handler<()> for F {
    fn allocate(self) -> RcBlock<(), ()> {
        RcBlock(block2::RcBlock::new(self))
    }
}
// The completion callback ignores the command buffer. Keep it opaque so
// callers cannot accidentally manufacture a long-lived Rust reference.
impl<'a, T, F: Fn(*mut c_void) + Send + Sync + 'static> Handler<(&'a T,)> for F {
    fn allocate(self) -> RcBlock<(&'a T,), ()> {
        RcBlock(block2::RcBlock::new(self))
    }
}
impl<A: Signature<()>> ConcreteBlock<A> {
    pub fn new(f: impl Handler<A>) -> Self {
        Self(f.allocate())
    }
    pub fn copy(self) -> RcBlock<A, ()> {
        self.0
    }
}

#[test]
fn completion_survives_copy_and_releases_capture() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let count = Arc::new(AtomicUsize::new(0));
    let shared = count.clone();
    let completion: RcBlock<(&u8,), ()> = ConcreteBlock::new(move |_opaque| {
        shared.fetch_add(1, Ordering::Release);
    })
    .copy();
    // The driver copies the block before the submitter releases its owner.
    let retained = completion.0.clone();
    drop(completion);
    retained.call((std::ptr::null_mut(),));
    assert_eq!(count.load(Ordering::Acquire), 1);
    drop(retained);
    assert_eq!(Arc::strong_count(&count), 1);
    ConcreteBlock::new(|| {}).copy().0.call(());
}
