//! Locks that threads can wait on, and guards that act when they drop. `MuVar` is a mutex bonded to a
//! condvar and `MuVarPause` one that can also be paused and closed; `SaveGuard` saves its value to a file
//! on drop, and `ReadMap`/`WriteMap` narrow a guard to one part of its value.

use super::*;
use std::ops::*;
use std::ptr::NonNull;
use lazy::Write;

// Locks ----------------------------------------------------------------------------------------------------------------------------------------------------------

/// A mutex bonded to a condvar: the basic "value that threads can wait on". Its lock never fails; a poisoned lock is taken as it stands.
#[derive(Debug, Default)]
pub struct MuVar<T> {mutex: Mutex<T>, changed: Condvar}

/// A `MuVar` that can also be paused (waiters sleep whatever the value says) and closed (every wait gives up, for good).
#[derive(Debug, Default)]
pub struct MuVarPause<T> {muvar: MuVar<pause::Inner<T>>}

// Guards ---------------------------------------------------------------------------------------------------------------------------------------------------------

/// A write guard that saves the value to a file when it drops.
pub struct SaveGuard<'a,G: DerefMut> {guard: G, path: &'a std::path::Path, is_save: bool, convert: Write<G::Target>}
/// A read guard narrowed to one part of the value, holding the original guard until it drops.
pub struct ReadMap<'a,G,T: ?Sized> {_guard: G, ptr: NonNull<T>, _lt: std::marker::PhantomData<&'a T>}
/// A write guard narrowed to one part of the value, holding the original guard until it drops.
pub struct WriteMap<'a,G,T: ?Sized> {_guard: G, ptr: NonNull<T>, _lt: std::marker::PhantomData<&'a mut T>}
/// A lock on a `MuVar`. When it drops it unlocks, then wakes every waiter; `as_notify_one` and `as_notify_none` change that.
pub struct MuVarGuard<'a,T> {guard: Option<MutexGuard<'a,T>>, changed: base::Notify<'a>}
/// A lock on the value of a `MuVarPause`. When it drops it unlocks, then wakes every waiter;
/// `as_notify_one` and `as_notify_none` change that.
pub struct PauseGuard<'a,T> {guard: MuVarGuard<'a,pause::Inner<T>>}

macro_rules! Guard {

    ($Read:ty, $Write:ty) => {

        Guard!(@Read $Read);

        Guard!(@Write $Write);
        
    };

    (@Read $Read:ty) => {

        impl<'a,T> ReadGuard<'a> for $Read {

            fn map<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b Self::Target) -> &'b U) -> ReadMap<'a,Self,U> {

                let ptr = std::ptr::NonNull::from(f(&self));

                return ReadMap {_guard: self, ptr, _lt: std::marker::PhantomData};

            }

            fn map_opt<U: ?Sized>(self, f: impl for<'b> FnOnce(&'b Self::Target) -> Option<&'b U>) -> Option<ReadMap<'a,Self,U>> {

                let ptr = std::ptr::NonNull::from(f(&self)?);

                return Some(ReadMap {_guard: self, ptr, _lt: std::marker::PhantomData});

            }

        }
        
    };

    (@Write $Write:ty) => {

        impl<'a,T> WriteGuard<'a> for $Write {

            type SaveGuard = SaveGuard<'a,Self>;

            fn map<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> &'b mut U) -> WriteMap<'a,Self,U> {

                let ptr = std::ptr::NonNull::from(f(&mut self));

                return WriteMap {_guard: self, ptr, _lt: std::marker::PhantomData};

            }

            fn as_save_guard(self, path: &'a std::path::Path, convert: Write<Self::Target>) -> Self::SaveGuard {

                return SaveGuard {guard: self, path, convert, is_save: true};
            
            }

        }
        
    };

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
    pub struct Inner<T> {item: T, close: bool, pause: bool}

    impl<T> MuVarPause<T> {

        pub const fn new(value: T) -> Self {

            return Self {muvar: MuVar::new(Inner {item: value, close: false, pause: false})};
            
        }

        pub fn lock<'a>(&'a self) -> PauseGuard<'a,T> {return PauseGuard {guard: self.muvar.lock()};}

        /// Blocks until `ready` holds while not paused; None if closed (before or during the wait).
        pub fn wait_until<'a>(&'a self, ready: impl Fn(&T) -> bool) -> Option<PauseGuard<'a,T>> {

            return self.lock().wait_until(ready);

        }

        /// As `wait_until`, giving up after `timeout`: None then, or if closed.
        pub fn wait_until_for<'a>(&'a self, timeout: std::time::Duration, ready: impl Fn(&T) -> bool) -> Option<PauseGuard<'a,T>> {

            return self.lock().wait_until_for(timeout, ready);

        }

        pub fn pause(&self) {self.muvar.lock().pause = true;}

        pub fn resume(&self) {self.muvar.lock().pause = false;}

        /// For good: every waiter wakes with None, and every later wait returns None at once; `lock` still works, so the last value can be read.
        pub fn close(&self) {self.muvar.lock().close = true;}

        // Only looking, so no one is woken.
        pub fn is_closed(&self) -> bool {return self.muvar.lock().as_notify_none().close;}

        pub fn is_paused(&self) -> bool {return self.muvar.lock().as_notify_none().pause;}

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

            /// Blocks until `ready` holds while not paused; None if closed (before or during the wait).
            pub fn wait_until(mut self, ready: impl Fn(&T) -> bool) -> Option<Self> {

                self.guard = self.guard.wait_until(|inner| Self::done(inner, &ready));

                return self.open();

            }

            /// As `wait_until`, giving up after `timeout`: None then, or if closed.
            pub fn wait_until_for(mut self, timeout: std::time::Duration, ready: impl Fn(&T) -> bool) -> Option<Self> {

                self.guard = self.guard.wait_until_for(timeout, |inner| Self::done(inner, &ready))?;

                return self.open();

            }

            /// A wait is over when the var is closed, or when it isn't paused and the value is ready.
            /// Closed has to end the wait, not block it, or `close` could never wake anyone.
            fn done(inner: &Inner<T>, ready: &impl Fn(&T) -> bool) -> bool {
                
                return inner.close || (!inner.pause && ready(&inner.item));
            
            }

            /// None if the wait ended because the var was closed. That waiter changed nothing, so it wakes no one.
            fn open(mut self) -> Option<Self> {

                if self.guard.close {self.guard.changed.as_notify_none(); return None;}

                return Some(self);

            }

        }

        impl<T> std::ops::Deref for PauseGuard<'_,T> {type Target = T; fn deref(&self) -> &T {return &self.guard.item;}}
        impl<T> std::ops::DerefMut for PauseGuard<'_, T> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.guard.item;}}

        Guard!(@Write PauseGuard<'a,T>);

    }

}

mod guard_wrappers {

    use super::*;

    Guard!(&T, &'a mut T);
    Guard!(std::cell::Ref<'a,T>, std::cell::RefMut<'a,T>);
    Guard!(std::sync::MutexGuard<'a,T>, std::sync::MutexGuard<'a,T>);
    Guard!(std::sync::RwLockReadGuard<'a,T>, std::sync::RwLockWriteGuard<'a,T>);

    mod save_guard {

        use super::*;

        impl<'a,G: DerefMut> SaveGuard<'a,G> {

            pub const fn new(guard: G, path: &'a std::path::Path, is_save: bool, convert: Write<G::Target>) -> Self {

                return Self {guard, path, is_save, convert};
                
            }

            pub const fn set_save(mut self, save: bool) -> Self {self.is_save = save; return self;}

        }

        impl<'a,G: DerefMut> Drop for SaveGuard<'a,G> {

            fn drop(&mut self) {

                if !self.is_save {return;}

                if let Err(e) = (self.convert)(&self.guard).and_then(|text| self.path.save(text)) {

                    eprintln!("save_guard: failed to save state to {}: {}", self.path.display(), e);

                }

            }

        }

        impl<G: DerefMut> std::ops::Deref for SaveGuard<'_,G> {type Target = G::Target; fn deref(&self) -> &Self::Target {return &self.guard;}}
        impl<G: DerefMut> DerefMut for SaveGuard<'_,G> {fn deref_mut(&mut self) -> &mut Self::Target {return &mut self.guard;}}

        impl<'a,G: DerefMut> WriteGuard<'a> for SaveGuard<'a,G> {

            type SaveGuard = Self;

            fn map<U: ?Sized>(mut self, f: impl for<'b> FnOnce(&'b mut Self::Target) -> &'b mut U) -> WriteMap<'a,Self,U> {

                let ptr = std::ptr::NonNull::from(f(&mut self));

                return WriteMap {_guard: self, ptr, _lt: std::marker::PhantomData};

            }

            fn as_save_guard(self, _: &std::path::Path, _: Write<G::Target>) -> Self::SaveGuard {

                std::eprintln!("Already a save guard");
                
                return self;
            
            }

        }

    }

    mod mapped {

        use super::*;

        impl<'a,G,T> ReadMap<'a,G,T> {

            pub const fn inner(&self) -> &T {return unsafe {self.ptr.as_ref()};}

        }

        impl<'a,G,T> Deref for ReadMap<'a,G,T> {type Target = T; fn deref(&self) -> &Self::Target {return self.inner();}}

        impl<'a,G,T> WriteMap<'a,G,T> {

            pub const fn inner(&self) -> &T {return unsafe {self.ptr.as_ref()};}

            pub const fn inner_mut(&mut self) -> &mut T {return unsafe {self.ptr.as_mut()};}

        }

        impl<'a,G,T> Deref for WriteMap<'a,G,T> {type Target = T; fn deref(&self) -> &Self::Target {return self.inner();}}
        impl<'a,G,T> DerefMut for WriteMap<'a,G,T> {fn deref_mut(&mut self) -> &mut Self::Target {return self.inner_mut();}}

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

        VAR.pause();
        *VAR.lock() = 5;

        assert!(VAR.is_paused());
        assert!(VAR.wait_until_for(SHORT, |value| *value == 5).is_none(), "ready, but paused");

        let waiter = std::thread::spawn(|| VAR.wait_until(|value| *value == 5).map(|guard| *guard));

        VAR.resume();

        assert_eq!(waiter.join().unwrap(), Some(5));

    }

    #[test]
    fn close_ends_every_wait_but_the_value_stays_readable() {

        static VAR: MuVarPause<u32> = MuVarPause::new(7);

        let waiter = std::thread::spawn(|| VAR.wait_until(|value| *value == 99).is_none());

        VAR.close();

        assert!(waiter.join().unwrap());
        assert!(VAR.is_closed());
        assert!(VAR.wait_until(|value| *value == 7).is_none(), "closed, even though ready");
        assert_eq!(*VAR.lock(), 7);

    }

}