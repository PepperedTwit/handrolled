//! Locks that threads can wait on, and guards that act when they drop. `MuVar` is a mutex bonded to a
//! condvar and `MuVarPause` one that can also be paused, interrupted and closed; `SaveGuard` saves its value to a file
//! on drop, `ReadMap`/`WriteMap` narrow a guard to one part of its value, and `ArcMap` does the same for an `Arc`.

pub use traits::*;

use super::*;
use std::ops::*;
use std::ptr::NonNull;
use lazy::Write;

/// The kind of the `Fail` a `Waited::Closed` becomes under `?`.
pub const CLOSED: &str = "closed";
/// The kind of the `Fail` a `Waited::Interrupted` becomes under `?`.
pub const INTERRUPTED: &str = "interrupted";
/// The kind of the `Fail` a `Waited::TimedOut` becomes under `?`.
pub const TIMED_OUT: &str = "timed out";

/// A part of what an `Arc` holds, keeping the whole alive: what `arc.map(..)` gives.
pub type ArcMap<T,U> = ReadMap<'static,Arc<T>,U>;

// Locks ----------------------------------------------------------------------------------------------------------------------------------------------------------

/// A mutex bonded to a condvar: the basic "value that threads can wait on". Its lock never fails; a poisoned lock is taken as it stands.
#[derive(Debug, Default)]
pub struct MuVar<T> {mutex: Mutex<T>, changed: Condvar}

/// A `MuVar` that can also be paused (waiters sleep whatever the value says), interrupted (every wait gives up until it is lowered) and closed (the same, for good).
#[derive(Debug, Default)]
pub struct MuVarPause<T> {muvar: MuVar<pause::Inner<T>>}

// Guards ---------------------------------------------------------------------------------------------------------------------------------------------------------

/// A write guard that writes to a file when it drops: `convert` gives the text, and `save` puts it in the file (the whole file is replaced unless the guard was made with `SaveGuard::custom`).
pub struct SaveGuard<'a,G: DerefMut> {
    
    path: &'a std::path::Path,
    inert: bool,
    convert: Write<G::Target>,
    save: guard_wrappers::SaveFn<G::Target>,
    error: Option<&'a OnceLock<Fail>>,
    inner: WriteMap<'a,G,G::Target>

}
/// A read guard narrowed to one part of the value, holding the original guard until it drops.
pub struct ReadMap<'a,G,T: ?Sized> {guard: G, ptr: NonNull<T>, _lt: std::marker::PhantomData<&'a T>}
/// A write guard narrowed to one part of the value, holding the original guard until it drops (a plain `&mut` is not held: `'a` keeps it borrowed).
pub struct WriteMap<'a,G,T: ?Sized> {guard: Option<G>, ptr: NonNull<T>, _lt: std::marker::PhantomData<&'a mut T>}
/// A lock on a `MuVar`. When it drops it unlocks, then wakes every waiter; `as_notify_one` and `as_notify_none` change that.
pub struct MuVarGuard<'a,T> {guard: Option<MutexGuard<'a,T>>, changed: base::Notify<'a>}
/// A lock on the value of a `MuVarPause`. When it drops it unlocks, then wakes every waiter;
/// `as_notify_one` and `as_notify_none` change that.
pub struct PauseGuard<'a,T> {guard: MuVarGuard<'a,pause::Inner<T>>}
/// How a `MuVarPause` wait ended; under `?` all but `Ready` become a `Fail` of kind `CLOSED`, `INTERRUPTED` or `TIMED_OUT`.
#[derive(Debug)]
#[must_use]
pub enum Waited<T> {Ready(T), Closed, Interrupted, TimedOut}
/// A sleep that can be cut short: while its interrupt is raised, `sleep` ends at once.
#[derive(Debug)]
pub struct Sleeper {var: MuVar<bool>}

macro_rules! Guard {

    ($Read:ty, $Write:ty) => {

        Guard!(@Read $Read);

        Guard!(@Write $Write);
        
    };

    (@Read $Read:ty) => {

        impl<'a,T: ?Sized> ReadGuard<'a> for $Read {

            fn _sealed() -> MrSealy {return MrSealy;}

        }
        
    };

    (@Write $Write:ty) => {

        impl<'a,T> WriteGuard<'a> for $Write {

            type SaveGuard = SaveGuard<'a,Self>;

            fn _sealed() -> MrSealy {return MrSealy;}

            fn as_save_guard(self, path: &'a std::path::Path, convert: Write<T>) -> Self::SaveGuard {

                return SaveGuard::new(path, convert, WriteGuard::map(self, |whole| whole), MrSealy);
            
            }

        }
        
    };

}

mod traits {

    use super::*;

    pub trait ReadGuard<'a>: std::ops::Deref + Sized {

        fn _sealed() -> MrSealy;

        fn map<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b Self::Target) -> &'b U) -> ReadMap<'a,Self,U> {

            let ptr = std::ptr::NonNull::from(f(&self));

            return ReadMap {guard: self, ptr, _lt: std::marker::PhantomData};

        }

        fn map_opt<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b Self::Target) -> Option<&'b U>) -> Option<ReadMap<'a,Self,U>> {

            let ptr = std::ptr::NonNull::from(f(&self)?);

            return Some(ReadMap {guard: self, ptr, _lt: std::marker::PhantomData});

        }

        /// As `map_opt`, keeping the reason: the guard is let go and `f`'s failure is returned.
        fn map_try<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b Self::Target) -> Attempt<&'b U>) -> Attempt<ReadMap<'a,Self,U>> {

            let ptr = match f(&self) {

                Ok(part) => std::ptr::NonNull::from(part),

                Err(err) => return Err(err),

            };

            return Ok(ReadMap {guard: self, ptr, _lt: std::marker::PhantomData});

        }

    }

    pub trait WriteGuard<'a>: std::ops::DerefMut + Sized {

        type SaveGuard;

        fn _sealed() -> MrSealy;

        fn map<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> &'b mut U) -> WriteMap<'a,Self,U> {

            let ptr = std::ptr::NonNull::from(f(&mut self));

            return WriteMap {guard: Some(self), ptr, _lt: std::marker::PhantomData};

        }

        fn map_opt<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> Option<&'b mut U>) -> Option<WriteMap<'a,Self,U>> {

            let ptr = std::ptr::NonNull::from(f(&mut self)?);

            return Some(WriteMap {guard: Some(self), ptr, _lt: std::marker::PhantomData});

        }

        /// As `map_opt`, keeping the reason: the guard is let go and `f`'s failure is returned.
        fn map_try<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> Attempt<&'b mut U>) -> Attempt<WriteMap<'a,Self,U>> {

            let ptr = match f(&mut self) {

                Ok(part) => std::ptr::NonNull::from(part),

                Err(err) => return Err(err),

            };

            return Ok(WriteMap {guard: Some(self), ptr, _lt: std::marker::PhantomData});

        }

        fn as_save_guard(self, path: &'a std::path::Path, convert: lazy::Write<Self::Target>) -> Self::SaveGuard;

    }

}

mod base {

    pub use notify::Notify;

    use super::*;

    impl<T> MuVar<T> {

        pub const fn new(value: T) -> Self {
            
            return Self {mutex: Mutex::new(value), changed: Condvar::new()};

        }

        pub fn lock<'a>(&'a self) -> MuVarGuard<'a,T> {

            return MuVarGuard {guard: Some(self.raw()), changed: Notify::All(&self.changed)};

        }

        /// Blocks until `ready` holds, then returns the lock.
        pub fn wait_until<'a>(&'a self, ready: impl Fn(&T) -> bool) -> MuVarGuard<'a,T> {

            return self.lock().wait_until(ready);

        }

        /// As `wait_until`, giving up after `timeout` with None.
        pub fn wait_until_for<'a>(&'a self, timeout: std::time::Duration, ready: impl Fn(&T) -> bool) -> Option<MuVarGuard<'a,T>> {

            return self.lock().wait_until_for(timeout, ready);

        }

        pub(super) fn raw(&self) -> MutexGuard<'_,T> {

            return match self.mutex.lock() {

                Result::Ok(guard) => guard,

                Result::Err(err) => {

                    eprintln!("MuVar: the lock was poisoned by a thread that panicked while holding it; carrying on with the value as it stands");

                    err.into_inner()

                }

            };

        }

    }

    impl<T> Lock for MuVar<T> {

        type Item = T;
        type WG<'a> = MuVarGuard<'a,T> where Self: 'a;
        type SG<'a> = <Self::WG<'a> as WriteGuard<'a>>::SaveGuard where Self: 'a;

        fn new(item: Self::Item) -> Self {return MuVar::new(item);}

        fn write_guard(&self) -> Self::WG<'_> {return self.lock();}

    }

    mod guard {

        use super::*;

        impl<'a,T> MuVarGuard<'a,T> {

            pub const fn new(guard: MutexGuard<'a,T>, condvar: &'a Condvar) -> Self {

                return Self {guard: Some(guard), changed: Notify::All(condvar)};

            }

            pub fn as_notify_all(mut self) -> Self {self.changed.as_notify_all(); return self;}

            pub fn as_notify_one(mut self) -> Self {self.changed.as_notify_one(); return self;}

            pub fn as_notify_none(mut self) -> Self {self.changed.as_notify_none(); return self;}


            /// Blocks until `ready` holds, then returns the lock.
            pub fn wait_until(mut self, ready: impl Fn(&T) -> bool) -> Self {

                let guard = self.guard.take().unwrap();

                self.guard.replace(
                    
                    self.changed.wait_while(
                    
                        guard, 
                        |value| !ready(value)).unwrap_or_else(|e| e.into_inner()
                    
                    )

                );

                return self;

            }

            /// As `wait_until`, giving up after `timeout` with None.
            pub fn wait_until_for(mut self, timeout: std::time::Duration, ready: impl Fn(&T) -> bool) -> Option<Self> {

                let guard = self.guard.take().unwrap();

                let (guard, waited) = self.changed.wait_timeout_while(
                    
                    guard, timeout,
                    |value| !ready(value)).unwrap_or_else(|e| e.into_inner()
                
                );

                // A waiter that gave up changed nothing, so it wakes no one on the way out.
                if waited.timed_out() {self.changed.as_notify_none(); return None;}

                self.guard.replace(guard);

                return Some(self);

            }

        }

        // Unlock first, so a woken waiter can take the lock straight away.
        impl<T> Drop for MuVarGuard<'_,T> {
            
            fn drop(&mut self) {
                
                drop(self.guard.take());
            
            }
        
        }
    
        impl<T> std::ops::Deref for MuVarGuard<'_,T> {type Target = T; fn deref(&self) -> &T {return self.guard.as_ref().unwrap();}}
        impl<T> std::ops::DerefMut for MuVarGuard<'_,T> {fn deref_mut(&mut self) -> &mut Self::Target {return self.guard.as_mut().unwrap();}}

        Guard!(@Write MuVarGuard<'a,T>);

    }

    mod notify {

        use super::*;

        macro_rules! Notify {

            ($({$Variants:ident, $Fn:ident}),*) => {
                
                pub enum Notify<'a> {

                    $($Variants(&'a Condvar),)*
                
                }

                impl<'a> Notify<'a> {

                    pub const fn condvar(&self) -> &'a Condvar {

                        return match self {

                            $(Self::$Variants(cv) => cv,)*

                        };

                    }

                    $(

                        pub const fn $Fn(&mut self) {

                            let condvar = self.condvar();

                            std::mem::forget(std::mem::replace(self, Self::$Variants(condvar)));

                        }

                    )*

                }
                
            };

        }

        Notify!({All, as_notify_all}, {One, as_notify_one}, {None, as_notify_none});

        impl Drop for Notify<'_> {

            fn drop(&mut self) {

                match self {

                    Notify::All(condvar) => condvar.notify_all(),
                    Notify::One(condvar) => condvar.notify_one(),
                    Notify::None(_) => {}

                };

            }
        }

        impl std::ops::Deref for Notify<'_> {type Target = Condvar; fn deref(&self) -> &Self::Target {return self.condvar();}}

    }

}

mod pause {

    use super::*;

    #[derive(Debug, Default)]
    pub struct Inner<T> {item: T, close: bool, pause: bool, interupt: bool}

    impl<T> MuVarPause<T> {

        pub const fn new(value: T) -> Self {

            return Self {muvar: MuVar::new(Inner {item: value, close: false, pause: false, interupt: false})};
            
        }

        pub fn lock<'a>(&'a self) -> PauseGuard<'a,T> {return PauseGuard {guard: self.muvar.lock()};}

        /// Blocks until `ready` holds while not paused; `Closed` or `Interrupted` if it is either, before or during the wait.
        pub fn wait_until<'a>(&'a self, ready: impl Fn(&T) -> bool) -> Waited<PauseGuard<'a,T>> {

            return self.lock().wait_until(ready);

        }

        /// As `wait_until`, giving up after `timeout` with `TimedOut`.
        pub fn wait_until_for<'a>(&'a self, timeout: std::time::Duration, ready: impl Fn(&T) -> bool) -> Waited<PauseGuard<'a,T>> {

            return self.lock().wait_until_for(timeout, ready);

        }

        /// For good: every waiter wakes with `Waited::Closed`, and every later wait returns it at once; `lock` still works, so the last value can be read.
        pub fn close(&self) {self.muvar.lock().close = true;}

        pub fn enable_pause(&self) {self.muvar.lock().pause = true;}

        pub fn disable_pause(&self) {self.muvar.lock().pause = false;}

        /// Every wait ends with `Waited::Interrupted` until `disable_interupt`.
        pub fn enable_interupt(&self) {self.muvar.lock().interupt = true;}

        pub fn disable_interupt(&self) {self.muvar.lock().interupt = false;}

        // Only looking, so no one is woken.
        pub fn is_closed(&self) -> bool {return self.muvar.lock().as_notify_none().close;}

        pub fn is_paused(&self) -> bool {return self.muvar.lock().as_notify_none().pause;}

        pub fn is_interupted(&self) -> bool {return self.muvar.lock().as_notify_none().interupt;}

    }

    impl<T> Lock for MuVarPause<T> {

        type Item = T;
        type WG<'a> = PauseGuard<'a,T> where Self: 'a;
        type SG<'a> = <Self::WG<'a> as WriteGuard<'a>>::SaveGuard where Self: 'a;

        fn new(item: Self::Item) -> Self {return MuVarPause::new(item);}

        fn write_guard(&self) -> Self::WG<'_> {return self.lock();}

    }

    mod guard {

        use super::*;

        impl<'a,T> PauseGuard<'a,T> {

            pub fn as_notify_all(mut self) -> Self {self.guard.changed.as_notify_all(); return self;}

            pub fn as_notify_one(mut self) -> Self {self.guard.changed.as_notify_one(); return self;}

            pub fn as_notify_none(mut self) -> Self {self.guard.changed.as_notify_none(); return self;}

            /// Blocks until `ready` holds while not paused; `Closed` or `Interrupted` if it is either, before or during the wait.
            pub fn wait_until(mut self, ready: impl Fn(&T) -> bool) -> Waited<Self> {

                self.guard = self.guard.wait_until(|inner| Self::done(inner, &ready));

                return self.open();

            }

            /// As `wait_until`, giving up after `timeout` with `TimedOut`.
            pub fn wait_until_for(mut self, timeout: std::time::Duration, ready: impl Fn(&T) -> bool) -> Waited<Self> {

                let Some(guard) = self.guard.wait_until_for(timeout, |inner| Self::done(inner, &ready)) else {return Waited::TimedOut;};

                self.guard = guard;

                return self.open();

            }

            /// A wait is over when the var is closed or interrupted, or when it isn't paused and the value is ready.
            /// Those two have to end the wait, not block it, or `close` and `enable_interupt` could never wake anyone.
            fn done(inner: &Inner<T>, ready: &impl Fn(&T) -> bool) -> bool {
                
                return inner.close || inner.interupt || (!inner.pause && ready(&inner.item));
            
            }

            /// `Closed` or `Interrupted` if the var is either; that waiter wakes no one.
            fn open(mut self) -> Waited<Self> {

                if !self.guard.close && !self.guard.interupt {return Waited::Ready(self);}

                self.guard.changed.as_notify_none();

                return if self.guard.close {Waited::Closed} else {Waited::Interrupted};

            }

        }

        impl<T> std::ops::Deref for PauseGuard<'_,T> {type Target = T; fn deref(&self) -> &T {return &self.guard.item;}}
        impl<T> std::ops::DerefMut for PauseGuard<'_, T> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.guard.item;}}

        Guard!(@Write PauseGuard<'a,T>);

    }
    
}

mod sleeper {

    use super::*;

    impl Sleeper {

        pub const fn new() -> Self {return Self {var: MuVar::new(false)};}

        /// `Ok` once `time` has passed; an `Err` of kind `INTERRUPTED` at once while the interrupt is raised, before or during.
        #[track_caller]
        pub fn sleep(&self, time: std::time::Duration) -> Attempt<()> {

            return match self.var.wait_until_for(time, |raised| *raised) {

                Some(raised) => {drop(raised.as_notify_none()); Err!(INTERRUPTED: "the sleep was interrupted")},
                None => Ok(()),

            };

        }

        pub fn enable_interupt(&self) {*self.var.lock() = true;}

        pub fn disable_interupt(&self) {*self.var.lock().as_notify_none() = false;}

        pub fn is_interupted(&self) -> bool {return *self.var.lock().as_notify_none();}

    }

    impl Default for Sleeper {fn default() -> Self {return Self::new();}}

}

mod waited {

    use super::*;
    use std::convert::Infallible;

    impl<T> Waited<T> {

        /// For a caller to whom a timeout is an ordinary no: `Ok(None)` then, and an `Err` of its kind when closed or interrupted.
        #[track_caller]
        pub fn in_time(self) -> Attempt<Option<T>> {

            return match self {

                Waited::Ready(ready) => Ok(Some(ready)),
                Waited::TimedOut => Ok(None),
                Waited::Closed => Err!(CLOSED: "the variable is closed"),
                Waited::Interrupted => Err!(INTERRUPTED: "the wait was interrupted"),

            };

        }

    }

    impl<T> std::ops::Try for Waited<T> {

        type Output = T;
        type Residual = Waited<Infallible>;

        fn from_output(output: T) -> Self {return Waited::Ready(output);}

        fn branch(self) -> std::ops::ControlFlow<Self::Residual, T> {

            return match self {

                Waited::Ready(ready) => std::ops::ControlFlow::Continue(ready),
                Waited::Closed => std::ops::ControlFlow::Break(Waited::Closed),
                Waited::Interrupted => std::ops::ControlFlow::Break(Waited::Interrupted),
                Waited::TimedOut => std::ops::ControlFlow::Break(Waited::TimedOut),

            };

        }

    }

    impl<T> std::ops::Residual<T> for Waited<Infallible> {type TryType = Waited<T>;}

    impl<T> std::ops::FromResidual<Waited<Infallible>> for Waited<T> {

        fn from_residual(residual: Waited<Infallible>) -> Self {

            return match residual {

                Waited::Ready(_) => unreachable!(),
                Waited::Closed => Waited::Closed,
                Waited::Interrupted => Waited::Interrupted,
                Waited::TimedOut => Waited::TimedOut,

            };

        }

    }

    impl<T> std::ops::FromResidual<Waited<Infallible>> for Attempt<T> {
                
        #[track_caller]
        fn from_residual(residual: Waited<Infallible>) -> Self {

            return match residual {

                Waited::Ready(_) => unreachable!(),

                Waited::Closed => Err!(CLOSED: "the variable is closed"),

                Waited::Interrupted => Err!(INTERRUPTED: "the wait was interrupted"),

                Waited::TimedOut => Err!(TIMED_OUT: "the wait ran out its time"),

            };
        
        }

    }

}

mod guard_wrappers {

    pub use save_guard::SaveFn;

    use super::*;

    // `&mut T` is a write guard too, but not through `Guard!`: see `mut_t`.
    Guard!(@Read &T);
    Guard!(std::cell::Ref<'a,T>, std::cell::RefMut<'a,T>);
    Guard!(std::sync::MutexGuard<'a,T>, std::sync::MutexGuard<'a,T>);
    Guard!(std::sync::RwLockReadGuard<'a,T>, std::sync::RwLockWriteGuard<'a,T>);
    Guard!(@Read Arc<T>);

    mod mut_t {

        use super::*;

        // A plain `&mut` can't go through `Guard!`: stored beside a pointer into its own data, it would be two exclusive references at once.
        // So nothing is stored, and the lifetime `'a` keeps the original borrowed (test `a_plain_reference_can_be_narrowed`).
        impl<'a,T: ?Sized> WriteGuard<'a> for &'a mut T {

            type SaveGuard = SaveGuard<'a,Self>;

            fn _sealed() -> MrSealy {return MrSealy;}

            fn map<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> &'b mut U) -> WriteMap<'a,Self,U> {

                let ptr = std::ptr::NonNull::from(f(self));

                return WriteMap {guard: None, ptr, _lt: std::marker::PhantomData};

            }

            fn map_opt<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> Option<&'b mut U>) -> Option<WriteMap<'a,Self,U>> {

                let ptr = std::ptr::NonNull::from(f(self)?);

                return Some(WriteMap {guard: None, ptr, _lt: std::marker::PhantomData});

            }

            fn map_try<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> Attempt<&'b mut U>) -> Attempt<WriteMap<'a,Self,U>> {

                let ptr = match f(self) {
                    
                    Ok(part) => std::ptr::NonNull::from(part),
                    Err(err) => return Err(err)
                
                };

                return Ok(WriteMap {guard: None, ptr, _lt: std::marker::PhantomData});

            }

            fn as_save_guard(self, path: &'a std::path::Path, convert: Write<T>) -> Self::SaveGuard {

                return SaveGuard::new(path, convert, WriteGuard::map(self, |whole| whole), MrSealy);
            
            }

        }

    }

    mod save_guard {

        use super::*;

        pub type SaveFn<T> = fn(OnDrop<'_,T>) -> Attempt<()>;

        /// What a `SaveGuard` hands its `save` function when it drops.
        pub struct OnDrop<'a,T: ?Sized> {pub path: &'a std::path::Path, pub convert: Write<T>, pub inner: &'a mut T}

        impl<'a,G: DerefMut> SaveGuard<'a,G> {

            pub const fn new(path: &'a std::path::Path, convert: Write<G::Target>, inner: WriteMap<'a,G,G::Target>, _: MrSealy) -> Self {

                return Self {path, convert, inner, inert: false, error: None, save: |on_drop| {

                    let convert = (on_drop.convert)(on_drop.inner)?;
                    
                    on_drop.path.as_io().save(convert)
                
                }};

            }

            pub const fn custom(path: &'a std::path::Path, convert: Write<G::Target>, save: SaveFn<G::Target>, inner: WriteMap<'a,G,G::Target>, _: MrSealy) -> Self {

                return Self {path, convert, inner, inert: false, error: None, save};

            }

            pub const fn set_save(mut self, save: bool) -> Self {self.inert = !save; return self;}

            pub const fn as_inert(self) -> Self {return self.set_save(false);}

            /// A failed save is put in `slot`, to be read once the guard has dropped; without one, or if the slot is already full, it is printed.
            pub const fn with_error(mut self, slot: &'a OnceLock<Fail>) -> Self {self.error = Some(slot); return self;}

            fn as_drop(&mut self) -> OnDrop<'_,G::Target> {return OnDrop {path: self.path, convert: self.convert, inner: &mut *self.inner};}

        }

        impl<'a,G: DerefMut> Drop for SaveGuard<'a,G> {

            fn drop(&mut self) {

                if self.inert {return;}

                if let Err(e) = (self.save)(self.as_drop()) {

                    let unsent = match self.error {
                        
                        Some(slot) => slot.set(e).err(),
                        None => Some(e)
                    
                    };

                    if let Some(e) = unsent {
                        
                        e.msg_append("\nsave_guard: failed to save")
                            .append_path(self.path)
                            .eprint();
                    
                    }

                }

            }

        }

        impl<G: DerefMut> std::ops::Deref for SaveGuard<'_,G> {type Target = G::Target; fn deref(&self) -> &Self::Target {return &self.inner;}}
        impl<G: DerefMut> DerefMut for SaveGuard<'_,G> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.inner;}}

        impl<'a,G: DerefMut> WriteGuard<'a> for SaveGuard<'a,G> {

            type SaveGuard = Self;

            fn _sealed() -> MrSealy {return MrSealy;}

            fn map<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> &'b mut U) -> WriteMap<'a,Self,U> {

                let ptr = std::ptr::NonNull::from(f(&mut self));

                return WriteMap {guard: Some(self), ptr, _lt: std::marker::PhantomData};

            }

            fn map_opt<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> Option<&'b mut U>) -> Option<WriteMap<'a,Self,U>> {

                let ptr = std::ptr::NonNull::from(f(&mut self)?);

                return Some(WriteMap {guard: Some(self), ptr, _lt: std::marker::PhantomData});

            }

            /// As `map_opt`, keeping the reason: the guard is let go and `f`'s failure is returned.
            fn map_try<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> Attempt<&'b mut U>) -> Attempt<WriteMap<'a,Self,U>> {

                let ptr = match f(&mut self) {

                    Ok(part) => std::ptr::NonNull::from(part),

                    Err(err) => return Err(err),

                };

                return Ok(WriteMap {guard: Some(self), ptr, _lt: std::marker::PhantomData});

            }

            fn as_save_guard(self, _: &std::path::Path, _: Write<G::Target>) -> Self::SaveGuard {

                std::eprintln!("Already a save guard");
                
                return self;
            
            }

        }

    }

    mod read_map {

        use super::*;

        impl<'a,G,T: ?Sized> ReadMap<'a,G,T> {

            pub const fn parent(&self) -> &G {return &self.guard;}

            pub const fn inner(&self) -> &T {return unsafe {self.ptr.as_ref()};}

            /// Narrows further under the same guard.
            pub fn map<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b T) -> &'b U) -> ReadMap<'a,G,U> {

                let ptr = NonNull::from(f(self.inner()));

                return ReadMap {guard: self.guard, ptr, _lt: std::marker::PhantomData};

            }

            pub fn map_opt<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b T) -> Option<&'b U>) -> Option<ReadMap<'a,G,U>> {

                let ptr = NonNull::from(f(self.inner())?);

                return Some(ReadMap {guard: self.guard, ptr, _lt: std::marker::PhantomData});

            }

            pub fn map_try<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b T) -> Attempt<&'b U>) -> Attempt<ReadMap<'a,G,U>> {

                let ptr = match f(self.inner()) {

                    Ok(part) => std::ptr::NonNull::from(part),

                    Err(err) => return Err(err),

                };

                return Ok(ReadMap {guard: self.guard, ptr, _lt: std::marker::PhantomData});

            }

        }

        impl<'a,T> ReadMap<'a,Arc<T>,T> {

            /// A new `Arc` of `value`, changed through `f` and narrowed to what that gives back.
            pub fn map_mut<U: ?Sized>(value: T, f: impl for<'b> FnOnce(&'b mut T) -> &'b U) -> ReadMap<'a,Arc<T>,U> {

                let mut guard = Arc::new(value);

                let value = Arc::get_mut(&mut guard).unwrap();

                let ptr = NonNull::from(f(value));

                return ReadMap {guard, ptr, _lt: std::marker::PhantomData};

            }

        }

        // SAFETY: it is a `G` and a `&T`: sending it sends the guard and shares the part, and sharing it shares both. The raw pointer is all
        // that keeps these from being automatic. A lock guard that must stay on its thread is not `Send`, so neither is its `ReadMap`.
        unsafe impl<G: Send,T: ?Sized + Sync> Send for ReadMap<'_,G,T> {}
        unsafe impl<G: Sync,T: ?Sized + Sync> Sync for ReadMap<'_,G,T> {}

        impl<'a,G,T: ?Sized> Deref for ReadMap<'a,G,T> {type Target = T; fn deref(&self) -> &Self::Target {return self.inner();}}

        // Only for an `Arc`: its clone holds the same value at the same address, which a guard in general does not promise.
        impl<T: ?Sized,U: ?Sized> Clone for ReadMap<'_,Arc<T>,U> {

            fn clone(&self) -> Self {return ReadMap {guard: self.guard.clone(), ptr: self.ptr, _lt: std::marker::PhantomData};}

        }

        impl<'a,G: Deref> ReadGuard<'a> for ReadMap<'a,G,G::Target> {

            fn _sealed() -> MrSealy {return MrSealy;}

        }

    }

    mod write_map {

        use super::*;

        impl<'a,G,T: ?Sized> WriteMap<'a,G,T> {

            pub const fn inner(&self) -> &T {return unsafe {self.ptr.as_ref()};}

            pub const fn inner_mut(&mut self) -> &mut T {return unsafe {self.ptr.as_mut()};}

            /// Narrows further under the same guard.
            pub fn map<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut T) -> &'b mut U) -> WriteMap<'a,G,U> {

                let ptr = NonNull::from(f(self.inner_mut()));

                return WriteMap {guard: self.guard, ptr, _lt: std::marker::PhantomData};

            }

            pub fn map_opt<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut T) -> Option<&'b mut U>) -> Option<WriteMap<'a,G,U>> {

                let ptr = NonNull::from(f(self.inner_mut())?);

                return Some(WriteMap {guard: self.guard, ptr, _lt: std::marker::PhantomData});

            }

            pub fn map_try<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut T) -> Attempt<&'b mut U>) -> Attempt<WriteMap<'a,G,U>> {

                let ptr = match f(&mut self) {

                    Ok(part) => std::ptr::NonNull::from(part),

                    Err(err) => return Err(err),

                };

                return Ok(WriteMap {guard: self.guard, ptr, _lt: std::marker::PhantomData});

            }

        }

        impl<'a,G,T: ?Sized> Deref for WriteMap<'a,G,T> {type Target = T; fn deref(&self) -> &Self::Target {return self.inner();}}
        impl<'a,G,T: ?Sized> DerefMut for WriteMap<'a,G,T> {fn deref_mut(&mut self) -> &mut Self::Target {return self.inner_mut();}}

        impl<'a,G: DerefMut> WriteGuard<'a> for WriteMap<'a,G,G::Target> {

            type SaveGuard = SaveGuard<'a,G>;

            fn _sealed() -> MrSealy {return MrSealy;}

            fn as_save_guard(self, path: &'a std::path::Path, convert: Write<G::Target>) -> SaveGuard<'a,G> {

                return SaveGuard::new(path, convert, self, MrSealy);
            
            }

        }

    }

}

#[cfg(test)]
mod tests {

    use super::*;
    use std::time::Duration;

    const SHORT: Duration = Duration::from_millis(30);

    #[test]
    fn muvar_waits_until_a_notifying_lock_changes_the_value() {

        static VAR: MuVar<u32> = MuVar::new(0);

        let waiter = std::thread::spawn(|| *VAR.wait_until(|value| *value == 2));

        *VAR.lock() = 1;
        *VAR.lock() = 2;

        assert_eq!(waiter.join().unwrap(), 2);
        assert!(VAR.wait_until_for(SHORT, |value| *value == 9).is_none());

    }

    #[test]
    fn as_notify_none_wakes_no_one() {

        static VAR: MuVar<bool> = MuVar::new(false);

        const WAIT: Duration = Duration::from_millis(300);

        let waiter = std::thread::spawn(|| {

            let start = std::time::Instant::now();

            // The condition is looked at once more when the time runs out, so this still comes back with the lock.
            return (VAR.wait_until_for(WAIT, |value| *value).is_some(), start.elapsed());

        });

        std::thread::sleep(SHORT);
        *VAR.lock().as_notify_none() = true;

        let (found, waited) = waiter.join().unwrap();

        assert!(found && waited >= WAIT, "never woken: it only saw the change when its own timeout ran out ({waited:?})");

    }

    #[test]
    fn map_narrows_a_muvar_guard_and_still_notifies_on_drop() {

        static VAR: MuVar<(u32, Vec<u32>)> = MuVar::new((1, Vec::new()));

        let waiter = std::thread::spawn(|| VAR.wait_until(|pair| !pair.1.is_empty()).1.len());

        std::thread::sleep(SHORT);

        let mut list = VAR.lock().map(|pair| &mut pair.1);
        list.push(5);
        drop(list);

        assert_eq!(waiter.join().unwrap(), 1, "dropping the mapped guard unlocked and woke the waiter");
        assert_eq!(*VAR.lock(), (1, vec![5]));

    }

    #[test]
    fn map_narrows_a_pause_guard() {

        static VAR: MuVarPause<(u32, u32)> = MuVarPause::new((1, 2));

        *VAR.lock().map(|pair| &mut pair.1) += 10;

        assert_eq!(*VAR.lock(), (1, 12));

    }

    #[test]
    fn as_notify_one_wakes_a_single_waiter() {

        static VAR: MuVar<u32> = MuVar::new(0);

        let waiters: Vec<_> = (0..3).map(|_| std::thread::spawn(|| {

            let Some(mut guard) = VAR.wait_until_for(Duration::from_millis(400), |value| *value > 0) else {return false;};

            *guard -= 1;
            drop(guard.as_notify_none());

            return true;

        })).collect();

        std::thread::sleep(SHORT);
        *VAR.lock().as_notify_one() = 1;

        assert_eq!(waiters.into_iter().map(|waiter| waiter.join().unwrap() as u32).sum::<u32>(), 1);

    }

    #[test]
    fn pause_holds_waiters_back_and_resume_lets_them_through() {

        static VAR: MuVarPause<u32> = MuVarPause::new(0);

        VAR.enable_pause();
        *VAR.lock() = 5;

        assert!(VAR.is_paused());
        assert!(matches!(VAR.wait_until_for(SHORT, |value| *value == 5), Waited::TimedOut), "ready, but paused");

        let waiter = std::thread::spawn(|| match VAR.wait_until(|value| *value == 5) {Waited::Ready(guard) => Some(*guard), _ => None});

        VAR.disable_pause();

        assert_eq!(waiter.join().unwrap(), Some(5));

    }

    #[test]
    fn close_ends_every_wait_but_the_value_stays_readable() {

        static VAR: MuVarPause<u32> = MuVarPause::new(7);

        let waiter = std::thread::spawn(|| matches!(VAR.wait_until(|value| *value == 99), Waited::Closed));

        VAR.close();

        assert!(waiter.join().unwrap());
        assert!(VAR.is_closed());
        assert!(matches!(VAR.wait_until(|value| *value == 7), Waited::Closed), "closed, even though ready");
        assert_eq!(*VAR.lock(), 7);

    }

    #[test]
    fn a_wait_that_does_not_get_the_lock_is_a_fail_of_its_kind_under_a_question_mark() {

        fn waits(var: &MuVarPause<u32>) -> Attempt<u32> {return Ok(*var.wait_until_for(SHORT, |value| *value == 1)?);}

        let var = MuVarPause::new(0);
        let kind = |var: &MuVarPause<u32>| match waits(var) {Err(fail) => fail.kind(), Ok(_) => None};

        assert_eq!(kind(&var), Some(TIMED_OUT));

        var.enable_interupt();

        assert_eq!(kind(&var), Some(INTERRUPTED));

        var.close();

        assert_eq!(kind(&var), Some(CLOSED), "closed goes before interrupted");

        assert!(matches!(waits(&MuVarPause::new(1)), Ok(1)));

    }

    #[test]
    fn a_sleeper_sleeps_its_time_out_unless_it_is_interrupted() {

        static NAP: Sleeper = Sleeper::new();

        let asked = std::time::Instant::now();

        assert!(NAP.sleep(SHORT).is_ok() && asked.elapsed() >= SHORT);

        let sleeper = std::thread::spawn(|| {let asked = std::time::Instant::now(); (NAP.sleep(Duration::from_secs(5)), asked.elapsed())});

        std::thread::sleep(SHORT);
        NAP.enable_interupt();

        let (cut, took) = sleeper.join().unwrap();

        assert!(matches!(cut, Err(fail) if fail.kind() == Some(INTERRUPTED)) && took < Duration::from_secs(1));
        assert!(NAP.is_interupted() && NAP.sleep(SHORT).is_err(), "and at once while it stays raised");

        NAP.disable_interupt();

        assert!(NAP.sleep(SHORT).is_ok());

    }

    #[test]
    fn in_time_makes_a_timeout_a_none_and_passes_the_rest_up() {

        let var = MuVarPause::new(1u32);

        assert!(matches!(var.wait_until_for(SHORT, |value| *value == 1).in_time(), Ok(Some(guard)) if *guard == 1));
        assert!(matches!(var.wait_until_for(SHORT, |value| *value == 2).in_time(), Ok(None)));

        var.enable_interupt();

        assert!(matches!(var.wait_until_for(SHORT, |value| *value == 1).in_time(), Err(fail) if fail.kind() == Some(INTERRUPTED)));

        var.close();

        assert!(matches!(var.wait_until_for(SHORT, |value| *value == 1).in_time(), Err(fail) if fail.kind() == Some(CLOSED)));

    }

    #[test]
    fn an_interupt_ends_every_wait_and_says_so() {

        static VAR: MuVarPause<u32> = MuVarPause::new(7);

        VAR.enable_pause();

        let waiter = std::thread::spawn(|| matches!(VAR.wait_until(|value| *value == 99), Waited::Interrupted));

        std::thread::sleep(SHORT);
        VAR.enable_interupt();

        assert!(waiter.join().unwrap() && VAR.is_interupted() && !VAR.is_closed());
        assert!(matches!(VAR.wait_until_for(SHORT, |value| *value == 7), Waited::Interrupted), "interrupted, even though ready");
        assert_eq!(*VAR.lock(), 7);

        VAR.disable_interupt();

        assert!(matches!(VAR.wait_until_for(SHORT, |value| *value == 7), Waited::TimedOut));

        VAR.disable_pause();

        assert!(!VAR.is_interupted() && matches!(VAR.wait_until(|value| *value == 7), Waited::Ready(_)));

    }

    #[test]
    fn a_plain_reference_can_be_narrowed() {

        let mut pair = (1u32, String::from("cat"));

        let mut second = (&mut pair).map(|pair| &mut pair.1);

        second.push('s');

        fn bump(mut text: WriteMap<'_,&mut (u32, String),String>) {text.push('!');}

        bump(second);

        assert_eq!(pair, (1, "cats!".to_string()));

    }

    #[test]
    fn a_save_guard_over_a_plain_reference_can_be_narrowed_and_still_saves() {

        let dir = std::env::temp_dir().join(format!("handrolled_save_guard_{}", std::process::id()));
        let file = dir.join("pair.txt");

        std::fs::create_dir_all(&dir).unwrap();

        let mut pair = (1u32, String::from("cat"));

        (&mut pair).as_save_guard(&file, |pair| Ok(format!("{} {}", pair.0, pair.1))).map(|pair| &mut pair.1).push('s');

        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1 cats");

        std::fs::remove_dir_all(&dir).unwrap();

    }

    #[test]
    fn a_save_guard_that_is_switched_off_can_be_narrowed_without_touching_a_file() {

        let mut pair = (1u32, String::from("cat"));

        (&mut pair).as_save_guard(std::path::Path::new("never written"), |_| Ok(String::new())).as_inert().map(|pair| &mut pair.0).add_assign(1);

        assert_eq!(pair, (2, "cat".to_string()));

    }

    struct Book {pages: Vec<Page>}
    struct Page {lines: Vec<String>}

    fn book() -> Arc<Book> {

        return Arc::new(Book {pages: vec![Page {lines: vec!["a".to_string()]}, Page {lines: vec!["b".to_string(), "c".to_string()]}]});

    }

    #[test]
    fn arc_map_keeps_the_whole_alive_after_the_original_arc_is_dropped() {

        let whole = book();
        let page: ArcMap<Book,Page> = whole.clone().map(|book| &book.pages[1]);

        drop(whole);

        assert_eq!(page.lines, ["b", "c"]);

    }

    #[test]
    fn arc_map_clones_share_the_one_allocation() {

        let whole = book();
        let page = whole.clone().map(|book| &book.pages[0]);
        let again = page.clone();

        assert_eq!(Arc::strong_count(&whole), 3);
        assert!(std::ptr::eq(&*page, &*again));

        drop(page);
        drop(again);

        assert_eq!(Arc::strong_count(&whole), 1);

    }

    #[test]
    fn a_value_is_changed_as_it_goes_into_an_arc_and_narrowed_to_what_that_gives() {

        let line: ArcMap<Book,str> = ReadMap::map_mut(Book {pages: vec![Page {lines: vec!["a".to_string()]}]}, |book| {book.pages[0].lines.push("z".to_string()); book.pages[0].lines[1].as_str()});

        // the whole is read while the part is held, and the part again after: the part came from the change and outlives it
        assert_eq!((&*line, line.parent().pages[0].lines.len(), line.clone().len(), &*line), ("z", 2, 1, "z"));

    }

    #[test]
    fn arc_map_narrows_again_on_the_same_arc_and_to_unsized_parts() {

        let whole = book();
        let line: ArcMap<Book,str> = whole.clone().map(|book| &book.pages[1]).map(|page| &page.lines).map(|lines| lines[1].as_str());

        assert_eq!(Arc::strong_count(&whole), 2);

        drop(whole);

        assert_eq!(&*line, "c");

        // an `Arc` that itself holds an unsized value
        let text: Arc<str> = Arc::from("abc");
        let tail: ArcMap<str,str> = text.clone().map(|text| &text[1..]);

        drop(text);

        assert_eq!(&*tail, "bc");

    }

    #[test]
    fn arc_map_is_sent_and_shared_between_threads() {

        let line = book().map(|book| book.pages[1].lines[0].as_str());
        let there = line.clone();

        assert_eq!(std::thread::spawn(move || there.len()).join().unwrap(), 1);
        assert_eq!(std::thread::scope(|scope| scope.spawn(|| line.to_uppercase()).join().unwrap()), "B");

    }

    #[test]
    fn a_write_map_narrows_again_under_the_same_guard() {

        let lock = RwLock::new((1u32, (2u32, String::from("cat"))));

        let mut text: WriteMap<'_,RwLockWriteGuard<'_,(u32, (u32, String))>,str> = lock.write().unwrap().map(|whole| &mut whole.1).map(|pair| &mut pair.1).map(|text| text.as_mut_str());

        text.make_ascii_uppercase();

        assert!(lock.try_read().is_err(), "the one guard is still held");

        drop(text);

        let mut pair = (1u32, (2u32, 3u32));

        *(&mut pair).as_save_guard(std::path::Path::new("never written"), |_| Ok(String::new())).as_inert().map(|whole| &mut whole.1).map(|inner| &mut inner.0) += 5;

        assert_eq!((lock.read().unwrap().1.1.as_str(), pair), ("CAT", (1, (7, 3))));

    }

    #[test]
    fn a_write_guard_narrows_to_a_part_that_may_not_be_there() {

        let lock = RwLock::new(vec![1u32, 2]);

        *lock.write().unwrap().map_opt(|list| list.get_mut(1)).unwrap() += 10;

        assert!(lock.write().unwrap().map_opt(|list| list.get_mut(5)).is_none());
        assert!(lock.try_write().is_ok(), "a miss lets the guard go");

        let mut pair = (Some(1u32), 2u32);

        *(&mut pair).map_opt(|pair| pair.0.as_mut()).unwrap() += 1;

        assert_eq!((lock.into_inner().unwrap(), pair), (vec![1, 12], (Some(2), 2)));

    }

    #[test]
    fn map_try_narrows_or_hands_back_the_reason() {

        let lock = RwLock::new((vec![1u32, 2], String::from("cat")));

        fn at(list: &mut Vec<u32>, index: usize) -> Attempt<&mut u32> {

            let len = list.len();

            return match list.get_mut(index) {Some(item) => Ok(item), None => Err!("no item {index} in a list of {len}")};

        }

        // flat after a `map`, and after another `map_try`
        let mut item: WriteMap<'_,RwLockWriteGuard<'_,(Vec<u32>, String)>,u32> = lock.write().unwrap().map(|whole| &mut whole.0).map_try(|list| at(list, 1)).unwrap();

        *item += 10;

        drop(item);

        let Attempt::Err(fail) = lock.write().unwrap().map_try(|whole| at(&mut whole.0, 7)) else {panic!("found an item that is not there")};

        assert!(fail.to_string().contains("no item 7 in a list of 2"), "{fail}");
        assert!(lock.try_write().is_ok(), "a failure lets the guard go");

        let first: Attempt<ReadMap<'_,RwLockReadGuard<'_,(Vec<u32>, String)>,str>> = lock.read().unwrap().map_try(|whole| Ok(whole.1.as_str()));

        assert_eq!((&*first.unwrap(), lock.read().unwrap().0[1]), ("cat", 12));

    }

    #[test]
    fn a_failed_save_is_left_in_the_slot_the_guard_was_given() {

        let slot = OnceLock::new();
        let mut list = vec![1];

        (&mut list).as_save_guard(std::path::Path::new("/no such folder/list.json"), |_| Ok(String::new())).with_error(&slot).push(2);

        assert!(slot.get().is_some(), "the save could not be written");

        let slot = OnceLock::new();
        let file = std::env::temp_dir().join(format!("handrolled_with_error_{}", std::process::id()));

        (&mut list).as_save_guard(&file, |_| Ok(String::new())).with_error(&slot).push(3);

        assert!(slot.get().is_none(), "a save that works leaves it empty");

        std::fs::remove_file(file).unwrap();

    }

    #[test]
    fn a_save_guard_made_to_append_adds_only_what_its_function_gives() {

        // the list, and how much of it is in the file
        type State = (Vec<u32>, usize);

        fn whole(state: &State) -> Attempt<String> {return Ok(state.0.iter().map(|n| format!("{n}\n")).collect());}
        fn tail(state: &State) -> Attempt<String> {return Ok(state.0[state.1..].iter().map(|n| format!("{n}\n")).collect());}
        let append: guard_wrappers::SaveFn<State> = |on_drop| {

            let text = (on_drop.convert)(on_drop.inner)?;

            if text.is_empty() == false {on_drop.path.as_io().append_line(text)?;}

            on_drop.inner.1 = on_drop.inner.0.len();

            return Ok(());

        };

        let dir = std::env::temp_dir().join(format!("handrolled_append_guard_{}", std::process::id()));
        let file = dir.join("list.txt");

        std::fs::create_dir_all(&dir).unwrap();

        let mut state: State = (vec![1], 0);

        (&mut state).as_save_guard(&file, whole).0.push(2);

        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\n2\n");

        state.1 = state.0.len();
        SaveGuard::custom(&file, tail, append, (&mut state).map(|whole| whole), MrSealy).0.push(3);

        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\n2\n3\n");

        drop(SaveGuard::custom(&file, tail, append, (&mut state).map(|whole| whole), MrSealy));

        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\n2\n3\n", "nothing new, nothing written");

        // what a guard that is switched off leaves unwritten goes out with the next
        SaveGuard::custom(&file, tail, append, (&mut state).map(|whole| whole), MrSealy).as_inert().0.push(4);
        SaveGuard::custom(&file, tail, append, (&mut state).map(|whole| whole), MrSealy).0.push(5);

        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\n2\n3\n4\n5\n");

        std::fs::remove_dir_all(&dir).unwrap();

    }

}
