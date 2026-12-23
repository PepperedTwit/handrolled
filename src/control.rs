//! Who may act, and what keeps acting. `service`: a `Service` runs a `Work` on a thread of its own, one life after another, until it is
//! stopped; `stop_all` stops every service of the process, and `bound` ties a child process to the thread that started it. `lease`: a
//! `LeaseLock` records who holds something and until when, across separate calls. `scheduler`: an `Engine` runs one resource's events
//! one at a time, earliest first, and keeps them in a file across restarts. `rules`: conditional permissions and settings read from a file,
//! each decision with the lines that were tried and why.

use super::*;
use math::time::*;
use traits::*;
use std::thread::JoinHandle;
use std::time::Duration;

pub mod traits {

    use super::*;

    /// What a `Service` keeps running. Nothing in it may stop or start its own service and expect to wait for it: from the service's own
    /// thread a stop ends the life and returns at once, and a start is refused.
    pub trait Work: Send + Sync + 'static {

        /// How often a stop asks again for a life that has not ended to end: one may have been starting as it was first asked.
        fn again(&self) -> Duration;

        /// How long after a life has ended the next one starts.
        fn wait(&self) -> Duration;

        /// One life of the work: returns when it ends, by itself or because `end` made it, with the fault if it failed. A life that panics has failed.
        fn life(&self) -> Attempt<()>;

        /// Makes the life now running return. Called by a stop, on the stopper's thread: with no life running, and more than once.
        fn end(&self);

        /// Called after each life, on the service's thread, before the wait. `fault` is why the life failed, given only while the service is still on.
        fn ended(&self, fault: Option<Fail>);

    }

}

pub mod lease {

    use super::*;
    use std::fmt::Debug;
    use std::time::{Duration, Instant};

    /// Where a lease is held and waited on; cloned, it is the same lock.
    pub struct LeaseLock {lock: Arc<MuVarPause<Option<Lease>>>}

    /// Who holds something, and from when until when; a record rather than a lock, so it holds across separate calls.
    #[derive(Debug)]
    pub struct Lease {holder: Arc<str>, held: TimeInterval}

    /// Releases its lease when dropped, for work that holds it only inside one stretch of code.
    pub struct Leased<T: Debug = ()> {src: T, holder: Arc<str>, lock: LeaseLock}

    impl LeaseLock {

        /// Takes the lease for `holder`, released when what is given back is dropped; refused while a lease is live, one under the same name included.
        pub fn hold<T: Debug>(&self, src: T, holder: &str, ttl: std::time::Duration) -> Attempt<Leased<T>> {

            let hold = self.guard(src, holder);

            hold.renew(ttl)?;

            return Ok(hold);

        }

        /// A hold that has taken nothing yet: it is somebody, and holds the lease once `take` is given who.
        pub fn guard<T: Debug>(&self, src: T, holder: &str) -> Leased<T> {
            
            return Leased {src, holder: holder.into(), lock: self.clone()};
        
        }

        /// Writes the lease for `holder`, or moves its end to `ttl` from now keeping when it was first taken; refused while another hold's lease is live.
        pub fn take(&self, holder: &Arc<str>, ttl: Duration) -> Attempt<()> {

            let mut lease = self.write_guard();
            let now = Instant::now();

            let since = match lease.as_ref() {

                Some(l) if !l.held_by(holder) => return Err!("held by {} for {}s (expires in {}s)", l.holder, l.held.elapsed().as_secs(), l.remaining().as_secs()),
                Some(l) => *l.since(),
                None => now,

            };

            *lease = Some(Lease {holder: holder.clone(), held: TimeInterval::new(Some(since), Some(now + ttl), None)});

            return Ok(());

        }

        pub fn lease(&self) -> Option<Lease> {return self.write_guard().as_ref().cloned();}

        pub fn holder(&self) -> Option<Arc<str>> {return self.write_guard().as_ref().map(|l| &l.holder).cloned();}

        pub fn is_over(&self) -> bool {return self.write_guard().as_ref().is_some_and(|l| l.is_over());}

        pub fn since(&self) -> Option<Instant> {return self.write_guard().as_ref().map(|l| *l.held.start());}

        pub fn remaining(&self) -> Option<Duration> {return self.write_guard().as_ref().map(|l| l.held.remaining().unwrap_or_default());}

        /// Waits up to `time` for the lease to be `holder`'s; true once it is.
        pub fn wait_taken(&self, holder: &Arc<str>, time: Duration) -> bool {

            return matches!(self.lock.wait_until_for(time, |lease| lease.as_ref().is_some_and(|lease| lease.held_by(holder) && !lease.is_over())), Waited::Ready(_));

        }

        /// Waits up to `time` for `holder`'s lease to end, by a release, another's taking it or its time running out; woken by a release or a renewal. True once it has ended.
        pub fn wait_out(&self, holder: &Arc<str>, time: Duration) -> bool {

            let until = Instant::now() + time;

            loop {

                // nothing wakes a waiter when a lease's time runs out, so no one wait goes on past that moment (test `a_lease_that_runs_out_is_gone_and_another_may_take_it`)
                let left = until.saturating_duration_since(Instant::now());
                let wait = self.remaining().map_or(left, |lease| lease.min(left));

                if matches!(self.lock.wait_until_for(wait, |lease| !lease.as_ref().is_some_and(|lease| lease.held_by(holder) && !lease.is_over())), Waited::Ready(_)) {return true;}

                if left.is_zero() {return false;}

            }

        }

        fn write_guard(&self) -> PauseGuard<'_,Option<Lease>> {

            let mut lease = self.lock.write_guard();

            if lease.as_ref().is_some_and(|l| l.is_over()) {*lease = None;}

            return lease;

        }

    }

    impl Default for LeaseLock {fn default() -> Self {return Self {lock: Default::default()};}}

    impl Clone for LeaseLock {fn clone(&self) -> Self {return Self {lock: self.lock.clone()};}}

    mod lease {

        use super::*;

        impl Lease {

            pub fn holder(&self) -> &str {return &self.holder;}

            /// True for the hold that took it: the same name on another hold is not it.
            pub fn held_by(&self, holder: &Arc<str>) -> bool {return Arc::ptr_eq(&self.holder, holder);}

            pub fn is_over(&self) -> bool {return self.held.is_over();}

            /// When it was first taken: a renewal moves the end, not this.
            pub fn since(&self) -> &Instant {return self.held.start();}

            pub fn remaining(&self) -> std::time::Duration {return self.held.remaining().unwrap_or_default();}

        }

        impl Clone for Lease {

            fn clone(&self) -> Self {

                return Self {

                    holder: self.holder.clone(),
                    held: self.held.clone(),

                };

            }

        }

    }

    mod leased {

        use super::*;

        impl<T: Debug> Leased<T> {

            pub fn holder(&self) -> &Arc<str> {return &self.holder;}

            /// True when `lock` is the one this was taken on: a lease on any other lock says nothing about what `lock` guards.
            pub fn on(&self, lock: &LeaseLock) -> bool {return Arc::ptr_eq(&self.lock.lock, &lock.lock);}

            /// True while the lock's lease is the one this hold took: the same name on another hold is not it.
            pub fn live(&self) -> bool {return self.lock.holder().is_some_and(|l| Arc::ptr_eq(&l, &self.holder));}

            /// Takes the lease, or moves its end to `ttl` from now keeping when it was first taken; refused while another hold's lease is live.
            pub fn renew(&self, ttl: Duration) -> Attempt<()> {

                return match self.lock.take(&self.holder, ttl) {

                    Attempt::Err(e) => Err!("{:?}: {}", self.src, e.msg_take()),
                    taken => taken,

                };

            }

            /// True when this hold's lease was live and is now gone; false when it had already run out or been released.
            pub fn release(&self) -> bool {

                let mut lease = self.lock.write_guard();
                let mine = lease.as_ref().is_some_and(|l| Arc::ptr_eq(&l.holder, &self.holder));

                if mine {*lease = None;}

                return mine;

            }

        }

        impl<T: Debug> Drop for Leased<T> {fn drop(&mut self) {self.release();}}

        impl<T: Debug> std::ops::Deref for Leased<T> {type Target = T; fn deref(&self) -> &Self::Target {return &self.src;}}

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        const LONG: Duration = Duration::from_secs(60);
        const SHORT: Duration = Duration::from_millis(30);

        #[test]
        fn a_lease_is_refused_while_another_holds_it_and_freed_by_the_drop() {

            let lock = LeaseLock::default();
            let first = lock.hold("a job", "first", LONG).unwrap();

            assert!(first.live() && first.on(&lock) && !first.on(&LeaseLock::default()));
            assert_eq!((lock.holder().as_deref(), *first, lock.is_over()), (Some("first"), "a job", false));

            // refused to another, and to another hold under the same name; the refusal says who has it
            assert!(matches!(lock.hold((), "second", LONG), Err(fail) if fail.msg().contains("held by first")));
            assert!(lock.hold((), "first", LONG).is_err());

            drop(first);

            assert!(lock.lease().is_none() && lock.hold((), "second", LONG).ok().is_some_and(|second| second.live()));
            assert!(lock.lease().is_none(), "and that one went with its hold");

        }

        #[test]
        fn a_renewal_moves_the_end_and_keeps_the_start() {

            let lock = LeaseLock::default();
            let hold = lock.hold((), "holder", SHORT).unwrap();
            let since = lock.since().unwrap();

            hold.renew(LONG).unwrap();

            assert_eq!(lock.since(), Some(since));
            assert!(lock.remaining().is_some_and(|left| left > SHORT) && hold.release() && !hold.release() && !hold.live());

        }

        #[test]
        fn a_lease_that_runs_out_is_gone_and_another_may_take_it() {

            let lock = LeaseLock::default();
            let first = lock.hold((), "first", SHORT).unwrap();

            let asked = Instant::now();

            // a clone is the same lock; and the wait ends when the lease does, not when its own time is up
            assert!(lock.clone().wait_out(first.holder(), LONG) && asked.elapsed() < LONG / 2 && !first.live() && lock.lease().is_none());
            assert!(!lock.hold((), "other", LONG).ok().is_some_and(|other| lock.wait_out(other.holder(), SHORT)), "a lease that lasts is not waited out");

            let second = lock.hold((), "second", LONG).unwrap();

            // the first hold's drop must not take the second's lease with it
            drop(first);

            assert!(second.live());

        }

        #[test]
        fn a_guard_holds_nothing_until_it_takes() {

            let lock = LeaseLock::default();
            let hold = lock.guard((), "later");

            assert!(!hold.live() && lock.lease().is_none() && !lock.wait_taken(hold.holder(), SHORT));

            std::thread::scope(|scope| {

                scope.spawn(|| {std::thread::sleep(SHORT); hold.renew(LONG).unwrap();});

                // woken by the taking, well before the time is up
                assert!(lock.wait_taken(hold.holder(), LONG));

            });

            assert!(hold.live());

        }

    }

}

pub mod service {

    use super::*;

    thread_local! {

        /// The service this thread is the thread of, if any.
        static OWN: std::cell::Cell<*const Inner> = const {std::cell::Cell::new(std::ptr::null())};

    }

    /// Every service now on, in the order started. A service kept in a static is never dropped, so `stop_all` is how a process ends them.
    static STARTED: Mutex<Vec<Weak<Inner>>> = Mutex::new(Vec::new());

    /// Keeps one `Work` running on its own thread. A stop returns only when that thread has ended, and a start that comes during a stop waits for it, so two lives of one work never run together. Dropped, it stops.
    pub struct Service {inner: OnceLock<Arc<Inner>>}

    struct Inner {

        /// Waited on, so the wait between lives ends the moment it is stopped.
        on: MuVar<bool>,
        /// Threads started and threads ended: a count because a flag set back by the next start could be missed by the stop waiting on it (test `a_start_during_a_stop_waits_for_it`).
        threads: MuVar<(u64, u64)>,
        running: Mutex<Option<Running>>,
        /// How many lives have begun, over every start, and why the last one failed if it did.
        lives: std::sync::atomic::AtomicU64,
        fault: Mutex<Option<Fail>>,

    }

    struct Running {handle: JoinHandle<()>, work: Arc<dyn Work>, thread: u64}

    /// Counts the thread as ended however it ends, so a stop never waits on a thread that is gone.
    struct Gone(Arc<Inner>);

    /// Stops every service of the process that is on, the last started first, and gives how many.
    pub fn stop_all() -> usize {

        let mut stopped = 0;

        // taken off one at a time with the list let go in between: a stop takes itself off the list
        loop {

            let Some(service) = STARTED.lock().unwrap_or_else(|e| e.into_inner()).pop() else {return stopped};

            if service.upgrade().is_some_and(|service| service.stop()) {stopped += 1;}

        }

    }

    /// Makes the child that `command` starts die when the thread that started it does, however that happens: Linux sends it SIGKILL. Nothing is done on other systems.
    pub fn bound(command: &mut std::process::Command) -> &mut std::process::Command {

        #[cfg(target_os = "linux")]
        {

            use std::os::unix::process::CommandExt;

            unsafe extern "C" {fn prctl(option: i32, ...) -> i32; fn getppid() -> i32;}

            const PR_SET_PDEATHSIG: i32 = 1;
            const SIGKILL: std::ffi::c_ulong = 9;

            let parent = std::process::id() as i32;

            // Between the fork and the exec only calls that are safe there are made, and nothing is allocated.
            unsafe {command.pre_exec(move || {

                prctl(PR_SET_PDEATHSIG, SIGKILL);

                // a parent that ended before the call sends no signal
                if getppid() != parent {return Result::Err(std::io::ErrorKind::Other.into());}

                return Result::Ok(());

            });}

        }

        return command;

    }

    mod service {

        use super::*;

        impl Service {

            pub const fn new() -> Self {return Self {inner: OnceLock::new()};}

            pub fn is_on(&self) -> bool {return self.inner.get().is_some_and(|inner| *inner.on.lock().as_notify_none());}

            /// Runs `work` from now on; false when it was already on, and `work` is then dropped.
            pub fn start(&self, work: impl Work) -> bool {

                let inner = self.inner.get_or_init(|| 
                    
                    Arc::new(Inner {on: MuVar::new(false), threads: MuVar::new((0, 0)), running: Mutex::new(None), lives: Default::default(), fault: Mutex::new(None)})
                
                );

                // held until the thread is on file, so a stop that comes now finds it, and two callers can't both start it
                let mut on = loop {

                    let on = inner.on.lock().as_notify_none();

                    if *on {return false;}

                    if {let threads = inner.threads.lock().as_notify_none(); threads.0 == threads.1} {break on;}

                    // off with its thread still ending: a stop is under way
                    if inner.own() {return false;}

                    drop(on);
                    drop(inner.threads.wait_until(|(started, ended)| started == ended).as_notify_none());

                };

                *on = true;

                let thread = {let mut threads = inner.threads.lock().as_notify_none(); threads.0 += 1; threads.0};

                STARTED.lock().unwrap_or_else(|e| e.into_inner()).push(Arc::downgrade(inner));

                let (work, inner): (Arc<dyn Work>, _) = (Arc::new(work), inner.clone());
                let (kept, held) = (work.clone(), inner.clone());

                let handle = std::thread::spawn(move || {

                    let _gone = Gone(inner.clone());

                    OWN.set(Arc::as_ptr(&inner));

                    while *inner.on.lock().as_notify_none() {

                        inner.lives.fetch_add(1, std::sync::atomic::Ordering::SeqCst);

                        let fault = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work.life())) {

                            Result::Ok(Attempt::Err(fault)) => Some(fault),
                            Result::Ok(_) => None,
                            Result::Err(_) => Some(Fail!("a life panicked")),

                        };

                        let on = *inner.on.lock().as_notify_none();

                        // a life ended by a stop fails as a matter of course, and is not what the last one to fail of itself is asked for
                        if on {*inner.fault.lock().unwrap_or_else(|e| e.into_inner()) = fault.clone();}

                        work.ended(fault.filter(|_| on));

                        if inner.on.wait_until_for(work.wait(), |on| !*on).is_some_and(|on| {drop(on.as_notify_none()); return true;}) {break;}

                    }

                });

                *held.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running {handle, work: kept, thread});

                return true;

            }

            /// Ends the running life and waits for the thread; false when it was not on.
            pub fn stop(&self) -> bool {return self.inner.get().is_some_and(|inner| inner.stop());}

            /// How many lives it has begun, over every start: one more than the times it has started a life again.
            pub fn lives(&self) -> u64 {return self.inner.get().map_or(0, |inner| inner.lives.load(std::sync::atomic::Ordering::SeqCst));}

            /// Why the last life to end of itself failed; `None` if it ended well, or none has ended.
            pub fn fault(&self) -> Option<Fail> {return self.inner.get().and_then(|inner| inner.fault.lock().unwrap_or_else(|e| e.into_inner()).clone());}

            /// Whether the caller is on this service's own thread: inside its work.
            pub fn on_own_thread(&self) -> bool {return self.inner.get().is_some_and(|inner| inner.own());}

        }

        impl Default for Service {fn default() -> Self {return Self::new();}}
        impl Drop for Service {fn drop(&mut self) {self.stop();}}

    }

    mod inner {

        use super::*;

        impl Inner {

            /// Whether the calling thread is this service's own, which can't wait for itself to end.
            pub fn own(&self) -> bool {return std::ptr::eq(OWN.get(), self);}

            pub fn stop(&self) -> bool {

                let running = {

                    let mut on = self.on.lock();

                    // off already: if a stop is still under way, this one too returns only when the thread has ended
                    if !*on {

                        drop(on.as_notify_none());

                        if !self.own() {drop(self.threads.wait_until(|(started, ended)| started == ended).as_notify_none());}

                        return false;

                    }

                    *on = false;

                    // taken before `on` is let go, so a start that comes now can't put its own thread here first
                    self.running.lock().unwrap_or_else(|e| e.into_inner()).take()

                };

                self.unlist();

                let Some(Running {handle, work, thread}) = running else {return true};

                work.end();

                if self.own() {return true;}

                while self.threads.wait_until_for(work.again(), |(_, ended)| *ended >= thread).is_none() {work.end();}

                let _ = handle.join();

                return true;

            }

            pub fn unlist(&self) {STARTED.lock().unwrap_or_else(|e| e.into_inner()).retain(|other| !std::ptr::eq(other.as_ptr(), self));}

        }

        impl Drop for Gone {

            fn drop(&mut self) {

                // a panic in `ended` or `wait` ends the thread with nothing to run the next life: the service is then off, and lets its work go, as no stop will now take it (test `a_panic_outside_a_life_turns_it_off`)
                if std::thread::panicking() {

                    *self.0.on.lock() = false;
                    self.0.unlist();

                    drop(self.0.running.lock().unwrap_or_else(|e| e.into_inner()).take());

                }

                self.0.threads.lock().1 += 1;

            }

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;
        use std::time::Duration;
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

        /// A life that counts itself, fails at once when told to, and otherwise runs until it is ended.
        #[derive(Default)]
        struct Counted {lives: AtomicU32, ends: AtomicU32, faults: Mutex<Vec<String>>, fails: AtomicBool, ended: MuVar<bool>}

        struct Life(Arc<Counted>);

        impl Work for Life {

            fn wait(&self) -> Duration {return Duration::from_millis(40);}
            fn again(&self) -> Duration {return Duration::from_millis(10);}

            fn life(&self) -> Attempt<()> {

                let life = self.0.lives.fetch_add(1, SeqCst) + 1;

                if self.0.fails.load(SeqCst) {return Err!("life {life} failed");}

                *self.0.ended.lock() = false;
                drop(self.0.ended.wait_until(|ended| *ended));

                return Ok(());

            }

            fn end(&self) {self.0.ends.fetch_add(1, SeqCst); *self.0.ended.lock().as_notify_all() = true;}

            fn ended(&self, fault: Option<Fail>) {if let Some(fault) = fault {self.0.faults.lock().unwrap().push(fault.msg().trim().to_string());}}

        }

        fn pause(ms: u64) {std::thread::sleep(Duration::from_millis(ms));}

        fn alone() -> MutexGuard<'static,()> {return crate::control::tests::ONE.lock().unwrap_or_else(|e| e.into_inner());}

        #[test]
        fn a_life_that_fails_is_run_again_after_its_wait_and_its_fault_told() {

            let _alone = alone();

            let counted = Arc::new(Counted::default());
            let service = Service::default();

            counted.fails.store(true, SeqCst);

            assert!(service.start(Life(counted.clone())) && service.is_on());

            pause(110);

            // at 0, 40 and 80 ms
            let lives = counted.lives.load(SeqCst);

            assert!((2..=4).contains(&lives), "{lives} lives");
            assert!(service.stop() && !service.is_on() && !service.stop());

            // counted and kept, for whoever watches it from outside
            assert_eq!(service.lives(), counted.lives.load(SeqCst) as u64);
            assert!(service.fault().is_some_and(|fault| fault.msg().contains("failed")), "{:?}", service.fault());

            let faults = counted.faults.lock().unwrap().clone();

            assert_eq!(faults.len() as u32, counted.lives.load(SeqCst), "{faults:?}");
            assert!(faults[0].ends_with("life 1 failed") && faults[1].ends_with("life 2 failed"), "{faults:?}");

            // stopped in its wait, it runs no more
            pause(100);

            assert_eq!(counted.lives.load(SeqCst) as usize, faults.len());

        }

        #[test]
        fn started_twice_it_runs_once_and_a_stop_ends_the_life_and_joins() {

            let _alone = alone();

            let counted = Arc::new(Counted::default());
            let service = Service::default();

            assert!(service.start(Life(counted.clone())));
            assert!(!service.start(Life(counted.clone())), "a second start");

            pause(30);

            assert_eq!(counted.lives.load(SeqCst), 1);
            assert!(service.stop());
            // the thread has ended by the time the stop returns: nothing runs after it, and the life ended by the stop told no fault
            assert!(counted.ends.load(SeqCst) >= 1 && counted.faults.lock().unwrap().is_empty());

            pause(100);

            assert_eq!(counted.lives.load(SeqCst), 1);

            // and it starts again as new
            assert!(service.start(Life(counted.clone())));

            pause(30);

            assert!(counted.lives.load(SeqCst) == 2 && service.stop());

        }

        #[test]
        fn a_stop_racing_a_start_leaves_nothing_running() {

            let _alone = alone();

            for _ in 0..50 {

                let counted = Arc::new(Counted::default());
                let service = Service::default();

                assert!(service.start(Life(counted.clone())));
                // the life may not have begun, or may be about to wait: the stop asks again until the thread is gone
                assert!(service.stop());

                let lives = counted.lives.load(SeqCst);

                pause(2);

                assert!(!service.is_on() && counted.lives.load(SeqCst) == lives && lives <= 1, "{lives} lives");

            }

        }

        #[test]
        fn a_life_that_panics_has_failed_and_the_next_runs() {

            let _alone = alone();

            struct Panics(Arc<Mutex<Vec<String>>>);

            impl Work for Panics {

                fn wait(&self) -> Duration {return Duration::from_millis(20);}
                fn again(&self) -> Duration {return Duration::from_millis(10);}

                fn life(&self) -> Attempt<()> {panic!("a life panicked (a test)");}

                fn end(&self) {}

                fn ended(&self, fault: Option<Fail>) {if let Some(fault) = fault {self.0.lock().unwrap().push(fault.msg().trim().to_string());}}

            }

            let faults = Arc::new(Mutex::new(vec![]));
            let service = Service::default();

            assert!(service.start(Panics(faults.clone())));

            pause(70);

            assert!(service.stop() && !service.is_on());

            let faults = faults.lock().unwrap().clone();

            assert!(faults.len() >= 2 && faults.iter().all(|fault| fault.ends_with("a life panicked")), "{faults:?}");

        }

        /// The kernel's parent is the thread that started the child: when that thread ends, the bound child is killed, as it is when the whole
        /// process is. An unbound one lives on.
        #[test]
        #[cfg(target_os = "linux")]
        fn a_bound_child_dies_with_the_thread_that_started_it() {

            use std::os::unix::process::ExitStatusExt;

            let started = |bind: bool| std::thread::spawn(move || {

                let mut command = std::process::Command::new("sleep");

                command.arg("30");

                if bind {bound(&mut command);}

                command.spawn().unwrap()

            }).join().unwrap();

            let (mut tied, mut free) = (started(true), started(false));

            pause(200);

            assert_eq!(tied.try_wait().unwrap().and_then(|status| status.signal()), Some(9), "the bound child was not killed");
            assert!(free.try_wait().unwrap().is_none(), "the unbound child ended");

            let _ = free.kill(); let _ = free.wait();

        }

        #[test]
        fn dropped_it_stops_as_a_stop_does() {

            let _alone = alone();
            let counted = Arc::new(Counted::default());

            {

                let service = Service::default();

                assert!(service.start(Life(counted.clone())));

                pause(30);

            }

            // the drop has ended the life and joined the thread: only this test holds the work now
            assert!(counted.ends.load(SeqCst) >= 1 && counted.lives.load(SeqCst) == 1 && Arc::strong_count(&counted) == 1);

            pause(100);

            assert_eq!(counted.lives.load(SeqCst), 1);

        }

        #[test]
        fn stop_all_stops_every_service_on_the_last_started_first() {

            let _alone = alone();

            /// A life that writes its name down when it is ended.
            struct Named(&'static str, Arc<Mutex<Vec<&'static str>>>, MuVar<bool>);

            impl Work for Named {

                fn wait(&self) -> Duration {return Duration::from_millis(40);}
                fn again(&self) -> Duration {return Duration::from_millis(10);}

                fn life(&self) -> Attempt<()> {drop(self.2.wait_until(|ended| *ended)); return Ok(());}

                fn end(&self) {let mut ended = self.2.lock().as_notify_all(); if !*ended {self.1.lock().unwrap().push(self.0);} *ended = true;}

                fn ended(&self, _: Option<Fail>) {}

            }

            let order = Arc::new(Mutex::new(vec![]));
            let services: Vec<Service> = (0..3).map(|_| Service::default()).collect();

            for (service, name) in services.iter().zip(["first", "second", "third"]) {assert!(service.start(Named(name, order.clone(), MuVar::new(false))));}

            // one stopped by hand is off the list
            assert!(services[1].stop());
            assert_eq!(stop_all(), 2);
            assert_eq!(*order.lock().unwrap(), ["second", "third", "first"]);
            assert!(services.iter().all(|service| !service.is_on()) && stop_all() == 0);

        }

        #[test]
        fn a_start_during_a_stop_waits_for_it() {

            let _alone = alone();

            /// How many lives are running now, and the most there were at once.
            struct Shared {alive: std::sync::atomic::AtomicI32, most: std::sync::atomic::AtomicI32}

            struct Life(Arc<Shared>, MuVar<bool>);

            impl Work for Life {

                fn wait(&self) -> Duration {return Duration::from_millis(1);}
                fn again(&self) -> Duration {return Duration::from_millis(5);}

                fn life(&self) -> Attempt<()> {

                    self.0.most.fetch_max(self.0.alive.fetch_add(1, SeqCst) + 1, SeqCst);

                    *self.1.wait_until(|ended| *ended) = false;

                    self.0.alive.fetch_sub(1, SeqCst);

                    return Ok(());

                }

                fn end(&self) {*self.1.lock() = true;}

                fn ended(&self, _: Option<Fail>) {}

            }

            for round in 0..300 {

                let shared = Arc::new(Shared {alive: 0.into(), most: 0.into()});
                let service = Arc::new(Service::new());

                assert!(service.start(Life(shared.clone(), MuVar::new(false))));

                let (done, wait) = std::sync::mpsc::channel();
                let (stops, starts, second, also) = (service.clone(), service.clone(), shared.clone(), done.clone());

                std::thread::spawn(move || {stops.stop(); let _ = done.send(());});
                std::thread::spawn(move || {starts.start(Life(second, MuVar::new(false))); let _ = also.send(());});

                for _ in 0..2 {assert!(wait.recv_timeout(Duration::from_secs(5)).is_ok(), "round {round}: a stop or a start did not return");}

                service.stop();

                let (alive, most) = (shared.alive.load(SeqCst), shared.most.load(SeqCst));

                assert!(alive == 0 && most <= 1, "round {round}: {alive} lives after the stop, {most} at once");

            }

        }

        #[test]
        fn a_panic_outside_a_life_turns_it_off() {

            let _alone = alone();

            struct Told(Arc<AtomicU32>);

            impl Work for Told {

                fn wait(&self) -> Duration {return Duration::from_millis(1);}
                fn again(&self) -> Duration {return Duration::from_millis(5);}
                fn life(&self) -> Attempt<()> {self.0.fetch_add(1, SeqCst); return Ok(());}
                fn end(&self) {}
                fn ended(&self, _: Option<Fail>) {panic!("ended panicked (a test)");}

            }

            let lives = Arc::new(AtomicU32::new(0));
            let service = Service::new();

            assert!(service.start(Told(lives.clone())));

            pause(50);

            assert!(!service.is_on() && lives.load(SeqCst) == 1 && !service.stop() && stop_all() == 0);
            assert_eq!(Arc::strong_count(&lives), 1, "and the work is let go, with whatever it held");
            // and it starts again
            assert!(service.start(Told(lives.clone())));

            pause(50);

            assert_eq!(lives.load(SeqCst), 2);

        }

        #[test]
        fn a_stop_from_inside_the_work_ends_it_without_waiting_for_itself() {

            let _alone = alone();

            static SERVICE: Service = Service::new();

            struct Once(Arc<AtomicU32>);

            impl Work for Once {

                fn wait(&self) -> Duration {return Duration::from_millis(1);}
                fn again(&self) -> Duration {return Duration::from_millis(5);}
                fn life(&self) -> Attempt<()> {self.0.fetch_add(1, SeqCst); assert!(SERVICE.stop() && !SERVICE.stop() && !SERVICE.start(Once(self.0.clone()))); return Ok(());}
                fn end(&self) {}
                fn ended(&self, _: Option<Fail>) {}

            }

            let lives = Arc::new(AtomicU32::new(0));

            assert!(SERVICE.start(Once(lives.clone())));

            pause(50);

            assert!(!SERVICE.is_on() && lives.load(SeqCst) == 1);
            // its thread has ended, so a stop has nothing to wait for and a start is taken
            assert!(!SERVICE.stop() && SERVICE.start(Once(lives.clone())));

            pause(50);

            assert!(lives.load(SeqCst) == 2 && !SERVICE.is_on());

        }

    }

}

pub mod scheduler {

    use super::*;
    use lazy::*;
    use math::time::Moment;
    use std::cmp::Ordering;
    use std::path::*;
    use state::*;
    use key::*;
    use once::Once;

    /// What an event runs: handed the engine and the key it came off under. A time it gives back is when its key comes round, in place of its row's.
    pub type Act = Arc<dyn Fn(&Engine, &Key) -> Attempt<Option<Moment>> + Send + Sync>;
    /// An event's condition, asked before it runs and never under the engine's lock: a time is "not before then", and its key waits for it.
    pub type Gate = Arc<dyn Fn() -> Option<Moment> + Send + Sync>;
    /// What a key turns into when it comes off the heap: what to run, its condition, and when it is due again if it comes round.
    pub type Fetched = (Act, Option<Gate>, Option<Moment>);
    /// One map's way in: given a key, what it stands for now, or nothing when its entry is gone or has changed since the key was made.
    pub type Get = Arc<dyn Fn(&Key) -> Option<Fetched> + Send + Sync>;
    /// What the engine does with a fault it survives (a row that failed or panicked, a stop that failed): whoever makes the engine says, so the
    /// engine names no log of its own.
    /// It must not panic: it is called where nothing catches it, and a life that ends on its panic is told to it again.
    pub type Fault = Arc<dyn Fn(Fail) + Send + Sync>;

    /// One resource's events: popped earliest first and run one at a time, on the engine's own thread. Clones share it; the last one outside the runner stops it.
    pub struct Engine {inner: Arc<Inner>}

    #[repr(C)]
    #[derive(Debug, Copy, Clone, Serialize, Deserialize)]
    pub struct Key<T: Copy = ()> {

        map: StaticStr,
        hash: u64,
        at: Moment,
        received: Moment,
        priority: i64,
        #[serde(skip)]
        running: bool,
        phant: std::marker::PhantomData<T>,

    }

    struct Inner {
            
        getter: Mutex<HashMap<StaticStr,Get>>,
        fault: Fault,
        once: once::Once,
        state: LazyLockStruct<MuVarPause<State>>,
        runner: service::Service,

    }

    mod engine {

        use super::*;

        impl Engine {

            /// The least a call or hold waits in the queue: even a free runner needs a moment to wake and take it, so a queue of 0 ("only if free now") is refused every time.
            pub const PICKUP: std::time::Duration = std::time::Duration::from_secs(1);
            /// For a condition that knows no end to say: how long until it is asked again.
            pub const RECHECK: std::time::Duration = std::time::Duration::from_secs(60);
            /// How long after its time a key may start, with the runner free, before the engine says so: a runner that wakes later than this was kept from running (a machine with no time to give it).
            pub const LATE: std::time::Duration = std::time::Duration::from_secs(1);

            /// Keeps its events in `path`: a recurring event pushed after a restart runs its missed slot first, and one that had asked to run again does so at the time it asked, with its tries.
            pub fn new(path: impl Into<PathBuf>, getter: impl IntoIterator<Item = (StaticStr, Get)>, lease: lease::LeaseLock, fault: Fault) -> Attempt<Self> {

                let state = LazyLockStruct::json(path.into());

                // a first run has no file yet: an empty state is written, so no guard taken later can fail on reading it
                if let path = state.file().path()? && !path.exists() {path.as_io().save("[[],[]]")?;}

                let inner = Arc::new(Inner {

                    state,
                    getter: Mutex::new(getter.into_iter().collect()),
                    fault,
                    once: once::Once::new(lease),
                    runner: service::Service::new(),

                });

                // the engine's own one-offs are a row of the table like any map's; reached weakly, as the table lives inside what the row reaches into
                let weak = Arc::downgrade(&inner);
                let once: Get = Arc::new(move |key: &Key| weak.upgrade()?.once.get(key));

                inner.getter.write_guard().insert(Once::MAP, once);

                return Ok(Self {inner});

            }

            pub fn is_running(&self) -> bool {return self.inner.runner.is_on();}

            /// Runs it on a `Service`'s thread, so a stop waits for that thread and `service::stop_all` stops it with the rest: for as long as the act then running takes, which is why a long act looks at `is_stopped` between its steps.
            /// Once stopped it is not started again: what it kept is for the next engine made on its file.
            pub fn start(&self) -> Attempt<()> {

                if self.inner.state.is_closed()? {return Err!("the engine was stopped");}
                if !self.inner.runner.start(Runner(self.clone())) {return Err!("the engine is already started");}

                return Ok(());

            }

            pub fn stop(&self) -> Attempt<()> {

                if !self.is_running() {return Ok(());}

                // closed here first, for the failure to be the caller's: the service's own `end` then finds it closed
                self.inner.state.close()?;
                self.inner.runner.stop();

                return Ok(());

            }

            /// Adds a key to wait for its time.
            pub fn push(&self, key: Key) -> Attempt<()> {

                let mut state = self.inner.state.save_guard()?;

                state.time.push(key.to_marked());

                drop(state.set_save(true));

                return Ok(());

            }

            /// As `push`, but due now: one that outranks the running key makes that act give way at its next `sleep`.
            pub fn push_urgent(&self, key: Key) -> Attempt<()> {

                let mut state = self.inner.state.save_guard()?;

                state.priority.push(key.again(Moment::now()).to_marked());

                drop(state.set_save(true));

                return Ok(());

            }

            /// A sleep on the engine: ends with kind `INTERRUPTED` on a stop or, for an act, when its key is no longer first.
            #[track_caller]
            pub fn sleep(&self, time: std::time::Duration) -> Attempt<()> {

                // only the act has a key to lose: any other thread sleeps until the time is up or the engine stops
                let inside = self.on_runner();
                let mut state = match self.inner.state.wait_until_for(time, |state| inside && !state.leads())? {

                    Waited::TimedOut => return Ok(()),
                    Waited::Ready(state) => state.as_notify_none(),
                    // stopped
                    _ => self.state(),

                };

                // giving way: its key waits on the heap again; a one-off's stays marked for the runner to tell
                if inside && state.running().is_some_and(|key| key.map() != once::Once::MAP) {state.unmark();}

                return Err!(INTERRUPTED: "the sleep was interrupted");

            }

            /// Brings the waiting key for `key`'s entry due now; if that entry is the one running, it runs once more when it ends. False when it is neither: the caller pushes a key.
            pub fn wake(&self, key: &Key) -> bool {

                let mut state = self.state_notify();
                let now = Moment::now();
                let mut keys = std::mem::take(&mut state.time).into_vec();
                let found = keys.iter_mut().find(|other| other.as_marked() == key && *other.at() > now).map(|other| *other = other.again(now)).is_some();

                state.time = keys.into();

                if found || state.waits(key, now) {return true;}

                let Some(running) = state.running().filter(|running| running.as_marked::<()>() == key).copied() else {return false};

                state.time.push(running.again(now).to_marked());

                return true;

            }

            /// Lends `read` what is queued, in the order it would run: what is due by priority, then the rest by time. It reads under the engine's lock, so it must not call the engine.
            pub fn list<R>(&self, read: impl FnOnce(&[&Key]) -> R) -> R {return read(self.state().sorted());}

            /// The key running now.
            pub fn running(&self) -> Option<Key> {return self.state().running().map(|key| key.to_marked());}

            /// Nothing running and nothing due.
            pub fn quiet(&self) -> bool {

                let state = self.state();

                return state.priority.is_empty() && !state.time.peek().is_some_and(|key| *key.at() <= Moment::now());

            }

            /// Whether it has been stopped: nothing queued will start any more.
            pub fn is_stopped(&self) -> bool {return self.inner.state.is_closed().unwrap_or(true);}

            /// Whether this is the engine's own thread, inside an act.
            pub fn on_runner(&self) -> bool {return self.inner.runner.on_own_thread();}

            /// Whether something due that would run outranks `priority`, or the asking act's own key is gone.
            pub fn outranked(&self, priority: i64) -> bool {

                let (now, inside) = (Moment::now(), self.on_runner());
                let due: Vec<Key> = {

                    let state = self.state();

                    // asked from inside an act whose key is no longer marked: it was removed, or has given way
                    if inside && state.running().is_none() {return true;}

                    state.priority.iter().filter(|key| !key.running).map(|key| key.to_marked::<()>())
                        .chain(state.time.iter().filter(|key| *key.at() <= now).map(|key| key.to_marked::<()>()))
                        .filter(|key| key.priority() > priority)
                        .collect()

                };

                // rows and conditions are asked outside the lock, as the runner asks them
                return due.into_iter().any(|key| self.fetch(&key).is_some_and(|(_, gate, _)| gate.is_none_or(|gate| gate().is_none())));

            }

            /// The next key once it is due, waiting for it; None once stopped.
            fn next(&self) -> Option<Key> {

                let earliest = |state: &State| state.time.peek().map(|key| *key.at());

                loop {

                    let first = {

                        // a lock that is refused once closed
                        let Waited::Ready(mut state) = self.inner.state.wait_until(|_| true).ok()? else {return None};

                        while state.time.peek().is_some_and(|key| *key.at() <= Moment::now()) {
                            
                            let key = state.time.pop().unwrap();
                            
                            state.priority.push(key.to_marked());
                        
                        }

                        if let Some(mut key) = state.priority.pop() {

                            key.running = true;

                            state.priority.push(key);

                            return Some(key.to_marked());

                        }

                        earliest(&state)

                    };

                    // a new earliest key (a push) wakes it as well, and the wait is worked out again; a stop is seen at the top
                    let ready = |state: &State| earliest(state) != first || !state.priority.is_empty() || first.is_some_and(|at| at <= Moment::now());

                    match first {

                        Some(at) => drop(self.inner.state.wait_until_for(Moment::now().until(at), ready)),

                        None => drop(self.inner.state.wait_until(ready)),

                    }

                }

            }
            
            fn run(&self) {

                // since when the runner has had nothing to run
                let mut free = Moment::now();
                // takes the running key off; false when it has given way or been removed
                let ended = |state: &mut State| {
                    
                    let before = state.priority.len();
                    
                    state.priority.retain(|key| !key.running); state.priority.len() < before
                
                };

                while let Some(key) = self.next() {

                    if let Some(late) = Self::late(*key.at(), free, Moment::now()) {
                        
                        (self.inner.fault)(Fail!("late": "scheduler: {} {:016x} started {late:?} late with the runner free", key.map().str, key.hash()));
                    
                    }

                    // a row or a condition that panics is the caller's code failing as an act's does: it is told, and the key goes as one its row no longer knows (test `a_row_or_a_condition_that_panics_is_told_and_its_key_dropped`)
                    let fetched = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.fetch(&key).map(|(act, gate, next)| (act, gate.and_then(|gate| gate()), next)))) {

                        Result::Ok(fetched) => fetched,
                        Result::Err(_) => {(self.inner.fault)(Fail!("scheduler: {} {:016x}: its row or its condition panicked", key.map().str, key.hash())); None},

                    };

                    let Some((act, until, next)) = fetched else {
                        
                        ended(&mut self.state());

                        free = Moment::now();
                        
                        continue;
                    
                    };

                    if let Some(until) = until {

                        let mut state = self.inner.state.save_guard().unwrap();

                        if ended(&mut state) && !state.waits(&key, until) {state.time.push(key.again(until).to_marked());}

                        drop(state.set_save(true));

                        free = Moment::now();

                        continue;

                    }

                    let mut interrupted = false;
                    let (asked, failed) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| act(self, &key))) {

                        Result::Ok(Attempt::Ok(asked)) => (asked, None),
                        Result::Ok(Attempt::Err(e)) => {interrupted = e.kind() == Some(INTERRUPTED); (None, Some(Fail!("scheduler: {} {:016x}: {}", key.map().str, key.hash(), e.msg().trim())))},
                        Result::Err(_) => (None, Some(Fail!("scheduler: {} {:016x} panicked", key.map().str, key.hash()))),

                    };

                    let stopped = self.is_stopped();
                    let mut state = self.inner.state.save_guard().unwrap();
                    let mine = state.running().is_some();
                    // unmarked: it gave way or was removed; marked: the kind counts only if its key is not first, never for a one-off
                    let gave = interrupted && (!mine || ((stopped || !state.leads()) && key.map() != once::Once::MAP));

                    if mine && gave {state.unmark();}

                    // a key of its entry already waiting no later stands for this turn: a second would double it
                    if mine && !gave && ended(&mut state) && let Some(at) = asked.or(next) && !state.waits(&key, at) {state.time.push(key.again(at).to_marked());}

                    drop(state.set_save(true));

                    if let Some(fail) = failed.filter(|_| !gave) {(self.inner.fault)(fail);}

                    free = Moment::now();

                }

            }

            /// How late a key due at `at` is in starting at `now`, if that is past `LATE` and the runner was free from `free`, before the key was due: one that came due while something ran is late for a reason.
            pub(super) fn late(at: Moment, free: Moment, now: Moment) -> Option<std::time::Duration> {

                let late = at.until(now);

                return (at >= free && late > Self::LATE).then_some(late);

            }

            /// What `key` stands for now, by its map's row: the row is taken out of the table first, so it is asked with no lock held.
            fn fetch(&self, key: &Key) -> Option<Fetched> {

                let get = self.inner.getter.write_guard().get(&key.map()).cloned()?;

                return get(key);

            }

            /// The state, without saving it; built in `new`, so it can't fail on the file.
            fn state_notify(&self) -> PauseGuard<'_,State> {return self.inner.state.write_guard().unwrap();}

            /// The state, without saving it; built in `new`, so it can't fail on the file.
            fn state(&self) -> PauseGuard<'_,State> {return self.state_notify().as_notify_none();}

        }

        impl Drop for Engine {

            /// The last handle outside the runner stops it. Two of the last dropped at one moment on two threads can each count the other and neither stop it: `stop` is the sure way.
            fn drop(&mut self) {
                
                if Arc::strong_count(&self.inner) == 2 {

                    if let Err(err) = self.stop() {

                        (self.inner.fault)(err);

                    }

                }
            
            }

        }

        impl Clone for Engine {fn clone(&self) -> Self {return Self {inner: self.inner.clone()};}}

        /// The engine as a `Service`'s work: one life is the runner's whole loop, which ends only when the state is closed.
        struct Runner(Engine);

        impl Work for Runner {

            fn again(&self) -> Duration {return Duration::from_millis(100);}

            /// Before the loop is taken up again after a life that panicked: an act, a row and a condition are each caught where they run, so that is the engine's own code failing.
            fn wait(&self) -> Duration {return Duration::from_secs(1);}

            fn life(&self) -> Attempt<()> {self.0.run(); return Ok(());}

            /// Closing can fail only where the state was never read, and there the loop has nothing to wait on and has ended by itself.
            fn end(&self) {let _ = self.0.inner.state.close();}

            fn ended(&self, fault: Option<Fail>) {

                let Some(fault) = fault else {return};

                // what was running when it failed is not running now
                if let Ok(mut state) = self.0.inner.state.write_guard() {state.priority.retain(|key| !key.running);}

                (self.0.inner.fault)(Fail!("scheduler: the runner failed and starts again: {}", fault.msg().trim()));

            }

        }

    }

    mod state {

        use super::*;

        /// Everything the runner and the pushers share, changed together under one lock.
        #[derive(Default)]
        pub struct State {
            
            pub time: BinaryHeap<Key<Time>>,
            pub priority: BinaryHeap<Key<Priority>>,
            /// Kept for its capacity: `sorted` fills it each time.
            list: brw::BrwVec<Key>,

        }

        impl State {

            /// The key the runner is running, unless it has given way or been removed.
            pub fn running(&self) -> Option<&Key<Priority>> {return self.priority.iter().find(|key| key.running);}

            /// Whether the key running is still the first: what an act asleep on the engine waits to stop being so.
            pub fn leads(&self) -> bool {return self.priority.peek().is_some_and(|key| key.running);}

            /// Takes the mark off the key running: it waits again, where it stands.
            pub fn unmark(&mut self) {

                let mut keys = std::mem::take(&mut self.priority).into_vec();

                for key in &mut keys {key.running = false;}

                self.priority = keys.into();

            }

            /// Whether a key for `key`'s entry waits to run at `by` or before.
            pub fn waits(&self, key: &Key, by: Moment) -> bool {

                return self.priority.iter().any(|other| other.as_marked() == key && !other.running) || self.time.iter().any(|other| other.as_marked() == key && *other.at() <= by);

            }

            /// In the order they would run: what is due by priority, then the rest by time; the sleeping ones are not listed.
            pub fn sorted(&mut self) -> &[&Key] {

                let mut fill = self.list.start();

                fill.extend(self.priority.iter().filter(|key| !key.running).map(Key::as_marked));

                fill.sort_unstable_by(|a, b| b.as_marked::<Priority>().cmp(a.as_marked()));

                let len = fill.len();

                fill.extend(self.time.iter().map(Key::as_marked));

                fill[len..].sort_unstable_by(|a, b| b.as_marked::<Time>().cmp(a.as_marked()));

                return fill.finish();

            }

        }
        
        impl Serialize for State {

            fn serialize<S: Serializer>(&self, serializer: S) -> Result<<S as Serializer>::Ok, <S as Serializer>::Error> {

                /// An iterator written as a list, element by element: cloned for each writing, as serde only lends itself.
                struct Each<I>(pub I);

                impl<I: Clone + Iterator<Item: Serialize>> Serialize for Each<I> {

                    fn serialize<S: Serializer>(&self, serializer: S) -> Result<<S as Serializer>::Ok, <S as Serializer>::Error> {
                        
                        return serializer.collect_seq(self.0.clone());
                    
                    }

                }

                return (
                    
                    Each(self.time.iter().filter(|&key| key.map() != once::Once::MAP)),
                    Each(self.priority.iter().filter(|&key| key.map() != once::Once::MAP)),

                ).serialize(serializer);

            }

        }

        impl<'de> Deserialize<'de> for State {

            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, <D as Deserializer<'de>>::Error> {

                let (time, priority) = <(Vec<Key<Time>>, Vec<Key<Priority>>)>::deserialize(deserializer)?;

                // a file from before one-offs were left out may hold their keys: a new one-off could have the same number
                let time = time.into_iter().filter(|key| key.map() != once::Once::MAP).collect();
                let priority = priority.into_iter().filter(|key| key.map() != once::Once::MAP).collect();

                return Result::Ok(Self {time, priority, ..Default::default()});
            
            }

        }

    }

    mod once {

        use super::*;
        use crate::control::lease::*;
        use std::sync::atomic::{*, Ordering as Atomic};

        /// The engine's own map: one-offs that no map of the caller's stands for (a call, a hold). Never saved, so a one-off still waiting at a stop is gone with it.
        pub struct Once {

            /// What waits, by its key's hash. Whoever takes an entry out has it: its act as it starts, or a caller giving up.
            map: Mutex<HashMap<u64, Fetched>>,
            /// The hash of the next one: counted, so two alike never share one.
            count: AtomicU64,
            /// Who holds the resource and until when: the resource's own lease, shared with it.
            lease: LeaseLock,

        }

        impl Once {

            pub fn new(lease: LeaseLock) -> Self {return Self {map: Default::default(), count: Default::default(), lease};}

            /// The name of its map, in its keys and in the table.
            pub const MAP: StaticStr = StaticStr::new("ONCE");

            /// What `key` stands for: its row of the table asks this. It stays in the map until it runs, as a row may be asked any number of times before, by the runner and by `outranked`.
            pub fn get(&self, key: &Key) -> Option<Fetched> {return self.map.write_guard().get(&key.hash()).cloned();}

        }

        impl Engine {

            /// Runs `act` once at `at`, then it is gone; not kept over a restart. Its key is given back, to wake or remove it by.
            pub fn once(&self, at: Moment, priority: i64, gate: Option<Gate>, act: Act) -> Attempt<Key> {

                let once = &self.inner.once;
                let key = Key::new(Once::MAP, once.count.fetch_add(1, Atomic::SeqCst), at, priority);

                let taken: Act = Arc::new(move |engine: &Engine, key: &Key| {

                    if engine.inner.once.map.write_guard().remove(&key.hash()).is_none() {return Ok(None);}

                    return act(engine, key);

                });

                once.map.write_guard().insert(key.hash(), (taken, gate, None));

                if let Attempt::Err(e) = self.push(key) {once.map.write_guard().remove(&key.hash()); return Attempt::Err(e);}

                return Ok(key);

            }

            /// Runs `task` as soon as its priority lets it and gives back what it returned; one that hasn't started within `queue` is taken off and refused.
            pub fn call<T: Send + 'static>(&self, name: &str, priority: i64, queue: std::time::Duration, task: impl FnOnce(&Engine) -> Attempt<T> + Send + 'static) -> Attempt<T> {

                let queue = queue.max(Self::PICKUP);
                let slot: Arc<MuVarPause<Option<Attempt<T>>>> = Default::default();
                let (task, filled) = (MuVar::new(Some(task)), slot.clone());

                let key = self.once(Moment::now(), priority, None, Arc::new(move |engine: &Engine, _: &Key| {

                    // a panic is its result too, or the caller would wait for good
                    if let Some(task) = task.lock().take() {
                        
                        *filled.lock() = Some(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| task(engine))).unwrap_or_else(|_| Err!("panicked")));
                    
                    }

                    return Ok(None);

                }))?;

                // waited in short pieces so a stop is seen: once the engine is stopped nothing queued will ever start, and its caller is told now rather than after its whole queue time
                let until: TimeInterval = (std::time::Instant::now(), queue).into();

                while !until.is_over() {

                    if let Waited::Ready(mut done) = slot.wait_until_for(std::time::Duration::from_millis(250), Option::is_some) {return done.take().unwrap();}

                    if self.is_stopped() && self.inner.once.map.write_guard().remove(&key.hash()).is_some() {self.remove(&key); return Err!("{name}: not started: the engine is stopping");}

                }

                if self.inner.once.map.write_guard().remove(&key.hash()).is_some() {self.remove(&key); return Err!("{name}: not started within {queue:?}");}

                // it started in time: its result comes when it ends
                return match slot.wait_until(Option::is_some) {Waited::Ready(mut done) => done.take(), _ => None}.unwrap_or_else(|| Err!("{name}: its result was lost"));

            }

            /// Takes the resource's lease for `holder` once what runs now has ended and nothing due outranks it; refused if that takes longer than `queue`. `src` is what the lease is on, reached through what is given back; the runner waits until that is dropped or `ttl` after it was taken or last renewed.
            pub fn hold<T: std::fmt::Debug>(&self, src: T, holder: &str, ttl: std::time::Duration, queue: std::time::Duration) -> Attempt<Leased<T>> {

                let queue = queue.max(Self::PICKUP);
                let lease = &self.inner.once.lease;

                // made here and taken by the job at its turn: the lease is the only thing the two threads share
                let hold = lease.guard(src, holder);
                let (mine, asked) = (hold.holder().clone(), hold.holder().clone());

                // just under the top, so nothing of the caller's goes before it; its act is the hold itself, and the runner waits in it
                let key = self.once(Moment::now(), i64::MAX - 1, None, Arc::new(move |engine: &Engine, _: &Key| {

                    let lease = &engine.inner.once.lease;

                    // woken by a renewal or a release; in short pieces, so a stop of the engine and the lease's own end are seen. A stopping engine leaves the lease with its holder.
                    if lease.take(&mine, ttl).is_ok() {while !engine.is_stopped() && !lease.wait_out(&mine, std::time::Duration::from_millis(250)) {}}

                    return Ok(None);

                }))?;

                if lease.wait_taken(&asked, queue) {return Ok(hold);}

                if self.inner.once.map.write_guard().remove(&key.hash()).is_some() {self.remove(&key); return Err!("{holder}: the resource wasn't free within {queue:?}");}

                // its act was first: the hold started as the wait ran out, or the lease is held outside the engine
                if lease.wait_taken(&asked, Self::PICKUP) {return Ok(hold);}

                return Err!("{holder}: the resource is held by {}", lease.holder().as_deref().unwrap_or("nobody"));

            }

            /// Who holds the resource now.
            pub fn holder(&self) -> Option<String> {return self.inner.once.lease.holder().map(|holder| holder.to_string());}

            /// Takes every key of `key`'s entry off, the running one too: that act's `sleep` ends `INTERRUPTED` and it is not run again.
            pub fn remove(&self, key: &Key) -> bool {

                let Attempt::Ok(mut state) = self.inner.state.save_guard() else {return false};
                let before = state.time.len() + state.priority.len();

                state.time.retain(|other| other.as_marked() != key);
                state.priority.retain(|other| other.as_marked() != key);

                let gone = state.time.len() + state.priority.len() < before;

                drop(state.set_save(gone));

                // only a one-off's: the table is by hash alone, and another map's key may carry the same number
                if key.map() == Once::MAP {self.inner.once.map.write_guard().remove(&key.hash());}

                return gone;

            }

        }

    }

    mod key {

        use super::*;

        /// An event waiting for its time: the earliest first.
        #[derive(Copy, Clone)]
        pub struct Time;
        /// An event that is due: the highest priority first.
        #[derive(Copy, Clone)]
        pub struct Priority;
        
        impl<T: Copy> Key<T> {

            /// A key into `map` for the entry whose hash is `hash`, due at `at`. The hash is the entry's own, made by whoever owns the map: an entry that changes has another hash, so a key made before finds nothing and is dropped.
            pub fn new(map: StaticStr, hash: u64, at: Moment, priority: i64) -> Self {
                
                return Self {map, hash, at, received: Moment::now(), priority, running: false, phant: std::marker::PhantomData};
            
            }

            pub const fn map(&self) -> StaticStr {return self.map;}

            pub const fn hash(&self) -> u64 {return self.hash;}

            pub const fn at(&self) -> &Moment {return &self.at;}

            pub const fn priority(&self) -> i64 {return self.priority;}

            /// The same key under another marker, which says only how it is ordered.
            pub const fn as_marked<U: Copy>(&self) -> &Key<U> {

                // sound because `Key` is `repr(C)` and its marker is only in a `PhantomData`, which has no size: every `Key<T>` is laid out the same (the tests run under Miri)
                return unsafe {std::mem::transmute(self)};

            }

            pub const fn to_marked<U: Copy>(self) -> Key<U> {return Key {map: self.map, hash: self.hash, at: self.at, received: self.received, priority: self.priority, running: self.running, phant: std::marker::PhantomData};}

            /// The same key due at another time, as if received now, and waiting.
            pub fn again(self, at: Moment) -> Self {return Self {at, received: Moment::now(), running: false, ..self};}

        }

        // BinaryHeap pops the greatest, so the earliest time compares greatest; at one time the higher priority, then the earlier received
        impl Ord for Key<Time> {
            
            fn cmp(&self, other: &Self) -> Ordering {
                
                return other.at.cmp(&self.at).then(self.priority.cmp(&other.priority)).then(other.received.cmp(&self.received));
            
            }
        
        }

        // once due, priority goes before time: a call outranks clock work that came due while the runner was busy
        impl Ord for Key<Priority> {
            
            fn cmp(&self, other: &Self) -> Ordering {

                return self.priority.cmp(&other.priority).then(other.at.cmp(&self.at)).then(other.received.cmp(&self.received));

            }

        }

        // unmarked, a key is the entry it stands for: its map and its hash, whenever it is due
        impl Eq for Key<()> {}
        impl<T: Copy> PartialEq<Key<T>> for Key<()> {fn eq(&self, other: &Key<T>) -> bool {return self.map == other.map && self.hash == other.hash;}}

        impl Eq for Key<Time> {}
        impl PartialEq for Key<Time> {fn eq(&self, other: &Self) -> bool {return self.cmp(other) == Ordering::Equal;}}
        impl PartialOrd for Key<Time> {fn partial_cmp(&self, other: &Self) -> Option<Ordering> {return Some(self.cmp(other));}}

        impl Eq for Key<Priority> {}
        impl PartialEq for Key<Priority> {fn eq(&self, other: &Self) -> bool {return self.cmp(other) == Ordering::Equal;}}
        impl PartialOrd for Key<Priority> {fn partial_cmp(&self, other: &Self) -> Option<Ordering> {return Some(self.cmp(other));}}

    }

    #[cfg(test)]
    mod tests {

        use super::*;
        use math::metric::*;
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering as Atomic};

        type Log = Arc<MuVar<Vec<&'static str>>>;

        fn alone() -> MutexGuard<'static,()> {return crate::control::tests::ONE.lock().unwrap_or_else(|e| e.into_inner());}

        fn path(name: &str) -> PathBuf {

            let path = std::env::temp_dir().join(format!("handrolled_scheduler_{name}_{}.json", std::process::id()));
            let _ = std::fs::remove_file(&path);

            return path;

        }

        fn log() -> Log {return Arc::new(MuVar::new(vec![]));}

        fn ms(n: i64) -> Exact<Second,Milli> {return Exact::milli(n as i128);}

        fn sleep(n: u64) {std::thread::sleep(std::time::Duration::from_millis(n));}

        /// A row that logs its name when run, with `gate` as its condition and `next` asked for its next time.
        fn row(log: &Log, name: &'static str, gate: Option<Gate>, next: impl Fn() -> Option<Moment> + Send + Sync + 'static) -> (StaticStr, Get) {

            let log = log.clone();
            let act: Act = Arc::new(move |_: &Engine, _: &Key| {log.lock().push(name); return Ok(None);});

            return (StaticStr::new(name), Arc::new(move |_: &Key| Some((act.clone(), gate.clone(), next()))));

        }

        fn key(map: &'static str, in_ms: i64, priority: i64) -> Key {return Key::new(StaticStr::new(map), 0, Moment::now() + ms(in_ms), priority);}

        #[test]
        fn runs_what_is_due_by_priority_and_the_rest_by_time() {

            let _alone = alone();

            let log = log();
            let engine = Engine::new(path("order"), [row(&log, "late", None, || None), row(&log, "low", None, || None), row(&log, "high", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("late", 150, 99)).unwrap();
            engine.push(key("low", -10, -10)).unwrap();
            engine.push(key("high", -5, 5)).unwrap();
            engine.start().unwrap();

            sleep(350);

            assert_eq!(log.lock()[..], ["high", "low", "late"]);
            assert!(engine.quiet() && engine.list(|keys| keys.is_empty()));

        }

        #[test]
        fn an_urgent_key_interrupts_what_sleeps_and_that_runs_again_after() {

            let _alone = alone();
            let (log, lease, faults) = (log(), lease::LeaseLock::default(), Arc::new(AtomicU32::new(0)));

            let long: (StaticStr, Get) = {

                let (log, lease) = (log.clone(), lease.clone());
                let act: Act = Arc::new(move |engine: &Engine, _: &Key| {

                    let _hold = lease.hold((), "long", std::time::Duration::from_secs(60))?;

                    log.lock().push("long starts");
                    engine.sleep(std::time::Duration::from_millis(if log.lock().len() > 1 {20} else {5000}))?;
                    log.lock().push("long ends");

                    return Ok(None);

                });

                (StaticStr::new("long"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let urgent: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |engine: &Engine, _: &Key| {engine.sleep(std::time::Duration::from_millis(60))?; log.lock().push("urgent"); return Ok(None);});

                (StaticStr::new("urgent"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let told = faults.clone();
            let engine = Engine::new(path("urgent"), [long, urgent, row(&log, "second", None, || None), row(&log, "minor", None, || None)], lease.clone(), Arc::new(move |_| {told.fetch_add(1, Atomic::SeqCst);})).unwrap();

            engine.push(key("long", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(100);

            assert!(lease.holder().as_deref() == Some("long") && log.lock()[..] == ["long starts"]);

            engine.push(key("minor", 0, 50)).unwrap();
            sleep(60);

            assert!(lease.holder().as_deref() == Some("long") && log.lock().len() == 1, "a higher priority alone interrupts nothing");

            engine.push_urgent(key("urgent", 5000, 90)).unwrap();
            sleep(30);

            assert!(lease.lease().is_none() && log.lock().len() == 1, "the long one gave way in its sleep, and let the resource go");

            // not above the one running: it interrupts nothing
            engine.push_urgent(key("second", 5000, 90)).unwrap();
            sleep(400);

            assert_eq!(log.lock()[..], ["long starts", "urgent", "second", "minor", "long starts", "long ends"]);
            assert!(faults.load(Atomic::SeqCst) == 0 && engine.quiet() && lease.lease().is_none());

        }

        #[test]
        fn a_fail_of_the_interrupted_kind_that_the_engine_did_not_cause_is_told_and_not_run_again() {

            let _alone = alone();
            let (runs, faults) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
            let own: (StaticStr, Get) = {

                let runs = runs.clone();
                let act: Act = Arc::new(move |_: &Engine, _: &Key| {runs.fetch_add(1, Atomic::SeqCst); return Err!(INTERRUPTED: "a wait of its own was interrupted");});

                (StaticStr::new("own"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let told = faults.clone();
            let engine = Engine::new(path("own_interrupt"), [own], Default::default(), Arc::new(move |_| {told.fetch_add(1, Atomic::SeqCst);})).unwrap();

            engine.push(key("own", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(150);

            assert_eq!((runs.load(Atomic::SeqCst), faults.load(Atomic::SeqCst), engine.quiet()), (1, 1, true));

        }

        #[test]
        fn an_act_that_asks_outranked_and_says_it_gave_way_is_run_again() {

            let _alone = alone();
            let (log, faults) = (log(), Arc::new(AtomicU32::new(0)));

            // it never sleeps on the engine: it asks between its steps, and says so by the kind of what it returns
            let polls: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |engine: &Engine, key: &Key| {

                    log.lock().push("polls");

                    if log.lock().len() > 1 {return Ok(None);}

                    for _ in 0..100 {sleep(10); if engine.outranked(key.priority()) {return Err!(INTERRUPTED: "gave way");}}

                    return Ok(None);

                });

                (StaticStr::new("polls"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let told = faults.clone();
            let engine = Engine::new(path("polls"), [polls, row(&log, "urgent", None, || None)], Default::default(), Arc::new(move |_| {told.fetch_add(1, Atomic::SeqCst);})).unwrap();

            engine.push(key("polls", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(50);
            engine.push_urgent(key("urgent", 0, 10)).unwrap();
            sleep(300);

            assert_eq!((log.lock().clone(), faults.load(Atomic::SeqCst), engine.quiet()), (vec!["polls", "urgent", "polls"], 0, true));

        }

        #[test]
        fn an_interrupted_one_off_is_told_and_an_interrupted_call_gives_its_caller_the_fail() {

            let _alone = alone();
            let (log, faults, ran) = (log(), Arc::new(MuVar::new(Vec::<String>::new())), Arc::new(AtomicU32::new(0)));
            let (told, count) = (faults.clone(), ran.clone());
            let engine = Engine::new(path("one_off"), [row(&log, "urgent", None, || None)], Default::default(), Arc::new(move |fail: Fail| told.lock().push(fail.msg().trim().to_string()))).unwrap();

            engine.start().unwrap();
            engine.once(Moment::now(), 0, None, Arc::new(move |engine: &Engine, _: &Key| {count.fetch_add(1, Atomic::SeqCst); engine.sleep(std::time::Duration::from_secs(5))?; return Ok(None);})).unwrap();
            sleep(50);
            engine.push_urgent(key("urgent", 0, 10)).unwrap();
            sleep(200);

            assert!(ran.load(Atomic::SeqCst) == 1 && faults.lock().len() == 1 && faults.lock()[0].contains("the sleep was interrupted") && log.lock()[..] == ["urgent"], "{:?}", &faults.lock()[..]);

            let caller = {let engine = engine.clone(); std::thread::spawn(move || engine.call("job", 0, std::time::Duration::from_secs(2), |engine| {engine.sleep(std::time::Duration::from_secs(5))?; return Ok(7u32);}))};

            sleep(50);
            engine.push_urgent(key("urgent", 0, 10)).unwrap();

            assert!(matches!(caller.join().unwrap(), Err(fail) if fail.kind() == Some(INTERRUPTED)) && faults.lock().len() == 1);

        }

        #[test]
        fn a_running_key_that_is_removed_ends_at_its_sleep_and_is_not_run_again() {

            let _alone = alone();
            let (log, faults) = (log(), Arc::new(AtomicU32::new(0)));

            // it comes round by its row, and would sleep for good
            let naps: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |engine: &Engine, _: &Key| {log.lock().push("naps"); loop {engine.sleep(std::time::Duration::from_millis(20))?;}});

                (StaticStr::new("naps"), Arc::new(move |_: &Key| Some((act.clone(), None, Some(Moment::now() + ms(40))))))

            };
            let told = faults.clone();
            let engine = Engine::new(path("removed"), [naps], Default::default(), Arc::new(move |_| {told.fetch_add(1, Atomic::SeqCst);})).unwrap();

            engine.push(key("naps", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(60);

            // one of the same entry waiting as well: both go with the one call
            engine.push(key("naps", 60_000, 0)).unwrap();

            assert!(engine.running().is_some() && engine.remove(&key("naps", 0, 0)) && engine.running().is_none() && !engine.wake(&key("naps", 0, 0)));

            sleep(200);

            assert_eq!((log.lock().clone(), faults.load(Atomic::SeqCst), engine.quiet(), engine.list(|keys| keys.len())), (vec!["naps"], 0, true, 0));
            assert!(!engine.remove(&key("naps", 0, 0)) && engine.sleep(std::time::Duration::from_millis(10)).is_ok());

            // a one-off that is removed is not told as a failure
            let once = engine.once(Moment::now(), 0, None, Arc::new(|engine: &Engine, _: &Key| {engine.sleep(std::time::Duration::from_secs(5))?; return Ok(None);})).unwrap();

            sleep(50);

            assert!(engine.remove(&once));

            sleep(100);

            assert!(faults.load(Atomic::SeqCst) == 0 && engine.quiet());

        }

        #[test]
        fn a_removed_key_that_never_sleeps_learns_of_it_from_outranked_and_no_other_is_disturbed() {

            let _alone = alone();
            let log = log();

            // at the top priority, so nothing due could outrank it
            let works: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |engine: &Engine, key: &Key| {

                    for _ in 0..100 {sleep(10); if engine.outranked(key.priority()) {log.lock().push("gave way"); return Ok(None);}}

                    log.lock().push("ran out");

                    return Ok(None);

                });

                (StaticStr::new("works"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let rests: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |engine: &Engine, _: &Key| {engine.sleep(std::time::Duration::from_millis(150))?; log.lock().push("rested"); return Ok(None);});

                (StaticStr::new("rests"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let engine = Engine::new(path("removed_asks"), [works, rests], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("rests", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(50);

            // neither waiting nor running: nothing is removed, and the one asleep sleeps on
            assert!(!engine.remove(&key("nobody", 0, 0)) && !engine.remove(&key("works", 0, 0)) && !engine.outranked(i64::MAX));

            sleep(200);

            assert_eq!(log.lock()[..], ["rested"]);

            engine.push(key("works", 0, i64::MAX)).unwrap();
            sleep(60);

            assert!(log.lock().len() == 1 && engine.remove(&key("works", 0, 0)));

            sleep(100);

            assert_eq!(log.lock()[..], ["rested", "gave way"]);
            assert!(engine.quiet() && !engine.outranked(i64::MAX));

        }

        #[test]
        fn a_key_stays_in_the_file_while_it_runs_and_a_wake_does_not_double_one_that_comes_round() {

            let _alone = alone();
            let (log, file) = (log(), path("kept"));

            let slow: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |_: &Engine, _: &Key| {log.lock().push("slow"); sleep(120); return Ok(None);});

                (StaticStr::new("slow"), Arc::new(move |_: &Key| Some((act.clone(), None, Some(Moment::now() + ms(3_600_000))))))

            };
            let engine = Engine::new(&file, [slow], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("slow", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(40);

            // a push saves the state: the one running is in it, as one waiting, for an engine made after the process died
            engine.push(key("other", 3_600_000, 0)).unwrap();

            assert!(engine.list(|keys| keys.len() == 1) && Engine::new(&file, [], Default::default(), Arc::new(|_| {})).unwrap().list(|keys| keys.iter().any(|&key| Key::map(key).str == "slow" && !key.running)));
            assert!(engine.wake(&key("slow", 0, 0)) && engine.wake(&key("slow", 0, 0)));

            sleep(400);

            // run once more for the wake, and one key for its next time, not two
            assert_eq!((log.lock().clone(), engine.list(|keys| keys.iter().filter(|&&key| Key::map(key).str == "slow").count())), (vec!["slow", "slow"], 1));

        }

        #[test]
        fn a_one_off_is_not_saved_and_one_in_an_old_file_is_not_read() {

            let _alone = alone();
            let (log, file) = (log(), path("stale"));

            // as an engine before this wrote it: a one-off due now, numbered 0 like the first of any engine
            std::fs::write(&file, serde_json::to_string(&([key("ONCE", 0, 0)], [(); 0])).unwrap()).unwrap();

            let engine = Engine::new(&file, [], Default::default(), Arc::new(|_| {})).unwrap();
            let act: Act = {let log = log.clone(); Arc::new(move |_: &Engine, _: &Key| {log.lock().push("once"); return Ok(None);})};

            engine.once(Moment::now() + ms(3_600_000), 0, None, act).unwrap();
            engine.start().unwrap();
            sleep(300);

            assert!(log.lock().is_empty() && engine.list(|keys| keys.len() == 1));
            assert!(!std::fs::read_to_string(&file).unwrap().contains("ONCE"));

        }

        #[test]
        fn an_urgent_key_waits_for_a_task_that_never_sleeps_on_the_engine() {

            let _alone = alone();
            let log = log();

            // its wait is not the engine's, so nothing can end it
            let slow: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |_: &Engine, _: &Key| {sleep(150); log.lock().push("slow"); return Ok(None);});

                (StaticStr::new("slow"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let engine = Engine::new(path("rerun"), [slow, row(&log, "urgent", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("slow", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(50);

            assert!(!engine.outranked(0));

            engine.push_urgent(key("urgent", 0, 10)).unwrap();

            assert!(engine.outranked(0), "which a long act can ask between its steps");

            sleep(300);

            assert_eq!(log.lock()[..], ["slow", "urgent"]);
            assert!(engine.quiet() && engine.sleep(std::time::Duration::from_millis(10)).is_ok() && engine.stop().is_ok());

        }

        #[test]
        fn a_key_no_row_knows_is_dropped() {

            let _alone = alone();

            let log = log();
            let gone: (StaticStr, Get) = (StaticStr::new("gone"), Arc::new(|_: &Key| None));
            let engine = Engine::new(path("dropped"), [gone, row(&log, "here", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("gone", 0, 0)).unwrap();
            engine.push(key("nobody", 0, 0)).unwrap();
            engine.push(key("here", 20, 0)).unwrap();
            engine.start().unwrap();

            sleep(150);

            assert_eq!(log.lock()[..], ["here"]);
            assert!(engine.list(|keys| keys.is_empty()));

        }

        #[test]
        fn a_row_that_gives_a_next_time_comes_round() {

            let _alone = alone();

            let (log, turns) = (log(), Arc::new(AtomicU32::new(0)));
            let engine = Engine::new(path("round"), [row(&log, "round", None, move || (turns.fetch_add(1, Atomic::SeqCst) < 2).then(|| Moment::now() + ms(60)))], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("round", 0, 0)).unwrap();
            engine.start().unwrap();

            sleep(400);

            assert_eq!(log.lock()[..], ["round", "round", "round"]);

        }

        #[test]
        fn a_condition_that_says_not_now_puts_it_back_and_a_wake_asks_again() {

            let _alone = alone();

            let (log, open) = (log(), Arc::new(AtomicBool::new(false)));
            let gate: Gate = {let open = open.clone(); Arc::new(move || (!open.load(Atomic::SeqCst)).then(|| Moment::now() + Engine::RECHECK))};
            let engine = Engine::new(path("gate"), [row(&log, "gated", Some(gate), || None)], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("gated", 0, 50)).unwrap();
            engine.start().unwrap();

            sleep(100);

            assert!(log.lock().is_empty() && engine.list(|keys| keys.len() == 1), "put back, not run");
            assert!(!engine.outranked(0), "one whose condition says not now does not outrank");

            open.store(true, Atomic::SeqCst);

            assert!(engine.wake(&key("gated", 0, 0)) && !engine.wake(&key("nobody", 0, 0)));

            sleep(100);

            assert_eq!(log.lock()[..], ["gated"]);

        }

        #[test]
        fn a_wake_during_its_act_runs_it_once_more() {

            let _alone = alone();

            let log = log();
            let slow: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |_: &Engine, _: &Key| {log.lock().push("slow"); sleep(120); return Ok(None);});

                (StaticStr::new("slow"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let engine = Engine::new(path("woken"), [slow], Default::default(), Arc::new(|_| {})).unwrap();

            engine.push(key("slow", 0, 0)).unwrap();
            engine.start().unwrap();

            sleep(40);

            assert_eq!(engine.running().map(|key| key.map().str), Some("slow"));
            assert!(engine.wake(&key("slow", 0, 0)) && engine.wake(&key("slow", 0, 0)), "two wakes in one act are one more run");

            sleep(450);

            assert_eq!(log.lock()[..], ["slow", "slow"]);

        }

        #[test]
        fn a_call_returns_its_result_and_gives_up_in_the_queue() {

            let _alone = alone();

            let engine = Engine::new(path("call"), [], Default::default(), Arc::new(|_| {})).unwrap();

            engine.start().unwrap();

            assert_eq!(engine.call("sum", 0, std::time::Duration::from_secs(2), |_| Ok(3 + 4)).unwrap(), 7);

            engine.once(Moment::now(), 0, None, Arc::new(|_: &Engine, _: &Key| {sleep(1400); return Ok(None);})).unwrap();
            sleep(50);

            assert!(engine.call("late", 0, std::time::Duration::ZERO, |_| Ok(())).is_err(), "not started within its queue time");

            sleep(1500);

            assert_eq!(engine.call("long", 0, std::time::Duration::ZERO, |_| {sleep(1300); return Ok(5);}).unwrap(), 5);

        }

        #[test]
        fn a_hold_parks_the_runner_until_it_drops() {

            let _alone = alone();

            let log = log();
            let engine = Engine::new(path("hold"), [row(&log, "work", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

            engine.start().unwrap();

            let hold = engine.hold((), "me", std::time::Duration::from_secs(5), std::time::Duration::from_secs(1)).unwrap();

            assert_eq!((&**hold.holder(), engine.holder().as_deref()), ("me", Some("me")));

            engine.push(key("work", 0, 0)).unwrap();
            sleep(120);

            assert!(log.lock().is_empty(), "held: nothing else runs");

            hold.renew(std::time::Duration::from_secs(5)).unwrap();
            drop(hold);
            sleep(150);

            assert_eq!(log.lock()[..], ["work"]);
            assert_eq!(engine.holder(), None);

        }

        #[test]
        fn a_hold_that_gives_up_is_taken_off_and_the_runner_is_not_parked_for_it() {

            let _alone = alone();

            let log = log();
            let engine = Engine::new(path("hold_gives_up"), [row(&log, "work", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

            engine.start().unwrap();
            engine.once(Moment::now(), i64::MAX, None, Arc::new(|_: &Engine, _: &Key| {sleep(1300); return Ok(None);})).unwrap();
            sleep(50);

            // busy for longer than it will wait
            assert!(matches!(engine.hold((), "me", std::time::Duration::from_secs(60), std::time::Duration::ZERO), Err(fail) if fail.msg().contains("wasn't free")));
            assert!(engine.list(|keys| keys.is_empty()) && engine.holder().is_none());

            engine.push(key("work", 0, 0)).unwrap();
            sleep(500);

            // the busy one has ended: nothing took the lease for a hold nobody has, and the runner went on
            assert_eq!((log.lock().clone(), engine.holder()), (vec!["work"], None));

        }

        #[test]
        fn a_row_or_a_condition_that_panics_is_told_and_its_key_dropped() {

            let _alone = alone();

            let (log, faults) = (log(), Arc::new(Mutex::new(Vec::<String>::new())));
            let told = faults.clone();
            let broken: (StaticStr, Get) = (StaticStr::new("broken"), Arc::new(|_: &Key| panic!("a row panicked (a test)")));
            let shut: Gate = Arc::new(|| panic!("a condition panicked (a test)"));

            let engine = Engine::new(path("row_panics"), [broken, row(&log, "shut", Some(shut), || None), row(&log, "fine", None, || None)], Default::default(), Arc::new(move |fail: Fail| told.lock().unwrap().push(fail.msg().trim().to_string()))).unwrap();

            engine.start().unwrap();
            engine.push(key("broken", 0, 2)).unwrap();
            engine.push(key("shut", 0, 1)).unwrap();

            sleep(200);

            // neither is left as the one running, so the engine is quiet and a wake for one finds nothing
            assert!(engine.is_running() && engine.quiet() && engine.running().is_none() && !engine.wake(&key("broken", 0, 0)), "{:?}", faults.lock().unwrap());
            assert_eq!(faults.lock().unwrap().iter().filter(|fault| fault.contains("panicked")).count(), 2, "{:?}", faults.lock().unwrap());

            // and what is pushed after them runs at once: nothing waited on a runner starting again
            engine.push(key("fine", 0, 0)).unwrap();

            sleep(200);

            assert_eq!(*log.lock(), ["fine"]);

            engine.stop().unwrap();

        }

        #[test]
        fn an_engine_whose_file_cant_be_read_is_not_started() {

            let _alone = alone();

            let file = path("unreadable");
            let engine = Engine::new(&file, [], Default::default(), Arc::new(|_| {})).unwrap();

            std::fs::write(&file, "not a state").unwrap();

            // nothing is left running to be stopped: a close can fail only here, where there is no state to close
            assert!(engine.start().is_err() && !engine.is_running() && engine.stop().is_ok() && service::stop_all() == 0);

            let _ = std::fs::remove_file(&file);

        }

        #[test]
        fn a_key_that_starts_late_with_the_runner_free_is_told() {

            let _alone = alone();

            let (free, second) = (Moment::now(), std::time::Duration::from_secs(1));

            // due after the runner fell free, and started well past the margin: the runner was kept from it
            assert_eq!(Engine::late(free + second, free, free + second * 4), Some(second * 3));
            // within the margin; and due before the runner was free, so late for a reason
            assert_eq!((Engine::late(free + second, free, free + second + second / 2), Engine::late(free - second, free, free + second * 9), Engine::late(free + second, free, free)), (None, None, None));

            // a key due while an act runs starts late and is not told; the fault it would be told by carries the kind
            let (log, kinds) = (log(), Arc::new(Mutex::new(Vec::<Option<&'static str>>::new())));
            let told = kinds.clone();
            let engine = Engine::new(path("late"), [row(&log, "waits", None, || None)], Default::default(), Arc::new(move |fail: Fail| told.lock().unwrap().push(fail.kind()))).unwrap();

            engine.start().unwrap();
            engine.once(Moment::now(), 0, None, Arc::new(|_: &Engine, _: &Key| {sleep(1300); return Ok(None);})).unwrap();

            sleep(50);

            engine.push(key("waits", 0, 0)).unwrap();

            sleep(1500);

            assert_eq!((log.lock().clone(), kinds.lock().unwrap().clone()), (vec!["waits"], vec![]));

            engine.stop().unwrap();

            assert_eq!(Fail!("late": "x").kind(), Some("late"));

        }

        #[test]
        fn an_engine_runs_as_a_service_and_stops_with_the_rest() {

            let _alone = alone();

            let (log, inside) = (log(), Arc::new(AtomicBool::new(false)));
            let seen = inside.clone();
            let asks: (StaticStr, Get) = (StaticStr::new("asks"), Arc::new(move |_: &Key| {

                let seen = seen.clone();

                return Some((Arc::new(move |engine: &Engine, _: &Key| {seen.store(engine.on_runner(), Atomic::SeqCst); return Ok(None);}) as Act, None, None));

            }));

            let engine = Engine::new(path("service"), [asks, row(&log, "after", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

            assert!(!engine.is_running() && engine.stop().is_ok() && !engine.is_stopped(), "a stop before any start is nothing");

            engine.start().unwrap();
            engine.push(key("asks", 0, 0)).unwrap();

            sleep(150);

            assert!(inside.load(Atomic::SeqCst) && !engine.on_runner() && engine.is_running() && engine.start().is_err());

            // what stops every service of the process stops this one, and leaves it as its own stop does
            engine.push(key("after", 3_600_000, 0)).unwrap();

            assert_eq!(service::stop_all(), 1);
            assert!(!engine.is_running() && engine.is_stopped() && engine.start().is_err() && engine.stop().is_ok() && log.lock().is_empty());

        }

        #[test]
        fn a_stop_ends_a_sleep_on_the_engine_and_keeps_the_task_for_the_next() {

            let _alone = alone();

            let (log, file, faults) = (log(), path("stop_sleep"), Arc::new(AtomicU32::new(0)));
            let naps: (StaticStr, Get) = {

                let log = log.clone();
                let act: Act = Arc::new(move |engine: &Engine, _: &Key| {log.lock().push("naps"); engine.sleep(std::time::Duration::from_secs(5))?; return Ok(None);});

                (StaticStr::new("naps"), Arc::new(move |_: &Key| Some((act.clone(), None, None))))

            };
            let told = faults.clone();
            let engine = Engine::new(&file, [naps], Default::default(), Arc::new(move |_| {told.fetch_add(1, Atomic::SeqCst);})).unwrap();

            engine.push(key("naps", 0, 0)).unwrap();
            engine.start().unwrap();
            sleep(50);

            // a thread that is not the runner, asleep on the engine as well
            let outside = {let engine = engine.clone(); std::thread::spawn(move || engine.sleep(std::time::Duration::from_secs(5)))};
            let asked = std::time::Instant::now();

            engine.stop().unwrap();

            assert!(asked.elapsed() < std::time::Duration::from_secs(1) && log.lock()[..] == ["naps"] && faults.load(Atomic::SeqCst) == 0);
            assert!(matches!(outside.join().unwrap(), Err(fail) if fail.kind() == Some(INTERRUPTED)) && asked.elapsed() < std::time::Duration::from_secs(1), "the stop woke that one too");
            assert!(engine.sleep(std::time::Duration::from_millis(10)).is_err(), "and a stopped engine lets nobody sleep on it");

            drop(engine);

            assert!(Engine::new(&file, [], Default::default(), Arc::new(|_| {})).unwrap().list(|keys| keys.len() == 1 && keys[0].map().str == "naps"));

        }

        #[test]
        fn a_stop_keeps_what_is_queued_for_the_next_engine() {

            let _alone = alone();

            let (log, file) = (log(), path("stop"));

            {

                let engine = Engine::new(&file, [row(&log, "later", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

                engine.push(key("later", 3_600_000, 3)).unwrap();
                engine.push(key("gone", 3_600_000, 0)).unwrap();
                engine.start().unwrap();

                assert!(engine.remove(&key("gone", 0, 0)) && !engine.remove(&key("gone", 0, 0)));

                engine.stop().unwrap();

                assert!(engine.start().is_err(), "an engine that was stopped stays stopped");

            }

            let engine = Engine::new(&file, [row(&log, "later", None, || None)], Default::default(), Arc::new(|_| {})).unwrap();

            assert!(engine.list(|keys| keys.len() == 1 && keys[0].map().str == "later" && keys[0].priority() == 3), "read back from the file");
            assert!(log.lock().is_empty());

        }

    }

}

/// Conditional permissions and settings, kept in a file anyone can read and git keeps the history of: each rule says what it sets for a name, when, and who ruled it and why. It knows nothing of what the names stand for: the caller hands in the facts.
pub mod rules {

    use super::*;
    use math::metric::*;
    use std::cell::RefCell;

    /// A default set of rules with another laid over it: a name the other has any line under is decided by the other, every name it says nothing
    /// of by the default. The choice is made name by name, so a set that speaks of one thing leaves every other refusal of the default standing.
    /// `D` and `B` are however the two are held: references, or guards that own their read of a file, so the whole can be given away. With no
    /// other laid over it, the default decides everything.
    pub struct Override<D: std::ops::Deref<Target = Rules>, B: std::ops::Deref<Target = Rules> = D> {default: D, by: Option<B>}

    /// One set of rules, as a file has them, with the clock its days are reckoned by: plain data. Reading it live, and again when the file changes, is
    /// whoever holds it; never written from here.
    pub struct Rules {rules: Vec<Rule>, offset: i64}

    /// What a rule sets: a yes or no, a number, or a word (a grade, a theme, a name).
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(untagged)]
    pub enum Value {Yes(bool), Number(f64), Word(String)}

    /// One condition of a rule: on another rule, which must allow or have one of the values given, or on a fact the caller knows, which must meet every test given.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    #[serde(untagged)]
    pub enum When {

        Rule {rule: String, #[serde(default, skip_serializing_if = "Vec::is_empty")] is: Vec<Value>},
        Fact {fact: String, #[serde(default, skip_serializing_if = "Vec::is_empty")] is: Vec<Value>, #[serde(default, skip_serializing_if = "Option::is_none")] at_least: Option<f64>, #[serde(default, skip_serializing_if = "Option::is_none")] below: Option<f64>},

    }

    /// One line of the file: `value` for `name` while every condition holds.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Rule {pub name: String, pub value: Value, #[serde(default, skip_serializing_if = "Vec::is_empty")] pub when: Vec<When>, pub why: String}

    /// How one condition came out: the fact as read, or the whole decision of the rule it names.
    #[derive(Clone, Debug)]
    pub enum Seen {Fact(Option<Value>), Rule(Box<Decision>), Loop}

    /// A condition with what was seen for it and whether it held.
    #[derive(Clone, Debug)]
    pub struct Check {pub when: When, pub seen: Seen, pub held: bool}

    /// One rule under the name, with its conditions as far as they were asked: they are asked in order and stop at the first that fails, so a costly fact behind a failed one is never read.
    #[derive(Clone, Debug)]
    pub struct Tried {pub line: usize, pub rule: Rule, pub checks: Vec<Check>}

    /// Every rule under a name in file order, and which one decided: the LAST whose conditions all hold.
    #[derive(Clone, Debug)]
    pub struct Decision {pub name: String, pub tried: Vec<Tried>, pub by: Option<usize>}

    /// Every decision one act needs: under its most specific name the file has a line for, and under each name it must also pass (its tags). Allowed only if each one is, so no line under one name can undo a no under another.
    #[derive(Clone, Debug)]
    pub struct Verdict {pub decisions: Vec<Decision>}

    /// Proof that an act was allowed when it was asked: only `Rules::permit` makes one, and it keeps the verdict that gave it.
    #[derive(Clone, Debug)]
    pub struct Permit {verdict: Verdict, at: Moment}

    /// What may act on a resource asks this first: a permit, or the verdict that refused.
    pub trait Guard<A>: Send + Sync {fn allow(&self, act: &A) -> Attempt<Result<Permit, Verdict>>;}

    mod inner {

        use super::*;

        impl Rules {

            /// How many hours after midnight UTC these rules' day begins.
            pub const fn offset(&self) -> i64 {return self.offset;}

            /// The day and the time of day that `at` is by these rules' clock.
            pub fn date(&self, at: Moment) -> Date {return at.date(Offset::new(Exact::hour(-(self.offset as i128))));}

            /// `rules` in file order, their days reset `offset` hours from UTC.
            pub const fn new(rules: Vec<Rule>, offset: i64) -> Self {return Self {rules, offset};}

            /// Whether any line stands under `name`, holding or not.
            pub fn names(&self, name: &str) -> bool {return self.rules.iter().any(|rule| rule.name == name);}

            /// What the rules decide for `name` now, with every rule under it and why each held or not.
            pub fn decide(&self, name: &str, fact: impl Fn(&str) -> Option<Value>) -> Attempt<Decision> {return self.decide_at(Moment::now(), name, fact);}

            /// As `decide`, judged as at `at`.
            pub fn decide_at(&self, at: Moment, name: &str, fact: impl Fn(&str) -> Option<Value>) -> Attempt<Decision> {return Ok(self.verdict_at(at, &[name], &[], fact)?.decisions.remove(0));}

            /// An act judged now under the first of `names` the file has any line for (most specific first; the last when none has), and under every one of `also`.
            pub fn verdict(&self, names: &[&str], also: &[&str], fact: impl Fn(&str) -> Option<Value>) -> Attempt<Verdict> {return self.verdict_at(Moment::now(), names, also, fact);}

            /// As `verdict`, judged as at `at`: the facts "time.weekday" ("Mon" .. "Sun") and "time.minutes" (since the day began) are the rules' own, by their clock; every other is `fact`'s, asked only as conditions need it, once per fact across the whole verdict.
            pub fn verdict_at(&self, at: Moment, names: &[&str], also: &[&str], fact: impl Fn(&str) -> Option<Value>) -> Attempt<Verdict> {

                let rules = &self.rules;
                let day = self.date(at);
                let read: RefCell<HashMap<String, Option<Value>>> = RefCell::new(HashMap::new());
                let ask = |name: &str| -> Option<Value> {

                    if let Some(value) = read.borrow().get(name) {return value.clone();}

                    let value = match name {

                        "time.weekday" => Some(Value::Word(day.weekday().to_string())),
                        "time.minutes" => Some(Value::Number(day.minutes() as f64)),
                        _ => fact(name),

                    };

                    read.borrow_mut().insert(name.to_string(), value.clone());

                    return value;

                };

                // a narrower name's no is reached before a wider one's yes: the most specific name decides, not the most permissive
                let own = names.iter().find(|name| rules.iter().any(|rule| rule.name == **name)).or(names.last()).ok_or_else(|| Fail!("rules: an act with no name"))?;

                return Ok(Verdict {decisions: std::iter::once(own).chain(also).map(|name| Self::judge(rules, name, &ask, &mut vec![name.to_string()])).collect()});

            }

            /// A permit when the rules allow the act now (see `verdict`); the verdict itself when they don't.
            pub fn permit(&self, names: &[&str], also: &[&str], fact: impl Fn(&str) -> Option<Value>) -> Attempt<Result<Permit, Verdict>> {

                let verdict = self.verdict(names, also, fact)?;

                return Ok(if verdict.allows() {Result::Ok(Permit {verdict, at: Moment::now()})} else {Result::Err(verdict)});

            }

            /// One name against the rules; `asking` holds the names being decided above it, so a rule that leads back to one of them is a loop and doesn't hold.
            fn judge(rules: &[Rule], name: &str, ask: &dyn Fn(&str) -> Option<Value>, asking: &mut Vec<String>) -> Decision {

                let mut tried = Vec::new();

                for (line, rule) in rules.iter().enumerate().filter(|(_, rule)| rule.name == name) {

                    let mut checks = Vec::new();

                    for when in &rule.when {

                        let (seen, held) = match when {

                            When::Rule {rule, ..} if asking.contains(rule) => (Seen::Loop, false),
                            When::Rule {rule, is} => {

                                asking.push(rule.clone());

                                let inner = Self::judge(rules, rule, ask, asking);

                                asking.pop();

                                let held = if is.is_empty() {inner.allows()} else {inner.value().is_some_and(|value| is.contains(value))};

                                (Seen::Rule(Box::new(inner)), held)

                            },
                            When::Fact {fact, is, at_least, below} => {

                                let read = ask(fact);
                                let number = match &read {Some(Value::Number(n)) => Some(*n), _ => None};
                                let held = read.is_some() && (is.is_empty() || is.iter().any(|value| Some(value) == read.as_ref())) && at_least.is_none_or(|least| number.is_some_and(|n| n >= least)) && below.is_none_or(|top| number.is_some_and(|n| n < top));

                                (Seen::Fact(read), held)

                            },

                        };

                        checks.push(Check {when: when.clone(), seen, held});

                        if !held {break;}

                    }

                    tried.push(Tried {line, rule: rule.clone(), checks});

                }

                let by = tried.iter().rposition(Tried::held);

                return Decision {name: name.to_string(), tried, by};

            }

        }
        
        impl Serialize for Rules {

            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {

                #[derive(Serialize)]
                struct File<'a> {offset: i64, rules: &'a [Rule]}

                return File {offset: self.offset, rules: &self.rules}.serialize(serializer);

            }

        }

        impl<'de> Deserialize<'de> for Rules {

            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {

                #[derive(Deserialize)]
                struct File {#[serde(default)] offset: i64, rules: Vec<Rule>}

                let File {offset, rules} = File::deserialize(deserializer)?;

                return Result::Ok(Self {rules, offset});

            }

        }

    }

    mod overrides {

        use super::*;

        impl Rules {

            /// These rules as the default, with `by` laid over them.
            pub const fn overrides<'a>(&'a self, by: &'a Rules) -> Override<&'a Rules> {return Override {default: self, by: Some(by)};}

        }

        impl<D: std::ops::Deref<Target = Rules>, B: std::ops::Deref<Target = Rules>> Override<D, B> {

            pub const fn new(default: D, by: Option<B>) -> Self {return Self {default, by};}

            pub fn default(&self) -> &Rules {return &self.default;}

            /// The default's: the two are judged by one clock.
            pub fn offset(&self) -> i64 {return self.default.offset;}

            /// As `Rules::date`, by the default's clock.
            pub fn date(&self, at: Moment) -> Date {return self.default.date(at);}

            /// Whether either set has any line under `name`.
            fn names(&self, name: &str) -> bool {return self.default.names(name) || self.by.as_ref().is_some_and(|by| by.names(name));}

            /// The set that decides `name`.
            fn of(&self, name: &str) -> &Rules {return match &self.by {Some(by) if by.names(name) => by, _ => &self.default};}

            pub fn decide(&self, name: &str, fact: impl Fn(&str) -> Option<Value>) -> Attempt<Decision> {return self.decide_at(Moment::now(), name, fact);}

            pub fn decide_at(&self, at: Moment, name: &str, fact: impl Fn(&str) -> Option<Value>) -> Attempt<Decision> {return self.of(name).decide_at(at, name, fact);}

            pub fn verdict(&self, names: &[&str], also: &[&str], fact: impl Fn(&str) -> Option<Value>) -> Attempt<Verdict> {return self.verdict_at(Moment::now(), names, also, fact);}

            /// As `Rules::verdict_at`: the act under the first of `names` either set has a line for (most specific first; the last when none has), and
            /// under every one of `also`, each decided by the set that speaks of it. A fact is asked once for the whole verdict.
            pub fn verdict_at(&self, at: Moment, names: &[&str], also: &[&str], fact: impl Fn(&str) -> Option<Value>) -> Attempt<Verdict> {

                let read: RefCell<HashMap<String, Option<Value>>> = RefCell::new(HashMap::new());
                let ask = |name: &str| -> Option<Value> {

                    if let Some(value) = read.borrow().get(name) {return value.clone();}

                    let value = fact(name);

                    read.borrow_mut().insert(name.to_string(), value.clone());

                    return value;

                };

                let own = names.iter().find(|name| self.names(name)).or(names.last()).ok_or_else(|| Fail!("rules: an act with no name"))?;
                let mut decisions = Vec::new();

                for name in std::iter::once(own).chain(also) {decisions.push(self.of(name).decide_at(at, name, &ask)?);}

                return Ok(Verdict {decisions});

            }

            /// A permit when the rules allow the act now (see `verdict`); the verdict itself when they don't.
            pub fn permit(&self, names: &[&str], also: &[&str], fact: impl Fn(&str) -> Option<Value>) -> Attempt<Result<Permit, Verdict>> {

                let verdict = self.verdict(names, also, fact)?;

                return Ok(if verdict.allows() {Result::Ok(Permit {verdict, at: Moment::now()})} else {Result::Err(verdict)});

            }

        }

    }

    mod decision {

        use super::*;

        impl Decision {

            /// The deciding rule's value; none when no rule held.
            pub fn value(&self) -> Option<&Value> {return self.by.map(|i| &self.tried[i].rule.value);}

            /// Only a holding rule that says yes allows: no rule in force is a no.
            pub fn allows(&self) -> bool {return self.value() == Some(&Value::Yes(true));}

            /// The deciding rule.
            pub fn rule(&self) -> Option<&Rule> {return self.by.map(|i| &self.tried[i].rule);}

            /// The deciding value when it is a word (a grade, a theme).
            pub fn word(&self) -> Option<&str> {return match self.value() {Some(Value::Word(word)) => Some(word), _ => None};}

            /// The deciding rule's line in the file, counted from 1, for a log to point at.
            pub fn line(&self) -> Option<usize> {return self.by.map(|i| self.tried[i].line + 1);}

        }

        impl std::fmt::Display for Decision {

            /// The trace: the outcome and the deciding line, then every rule under the name with each condition as seen; a rule a condition names is shown under it, indented.
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                fn write(f: &mut std::fmt::Formatter<'_>, decision: &Decision, depth: usize) -> std::fmt::Result {

                    let pad = "    ".repeat(depth);

                    match (decision.value(), decision.by) {

                        (Some(value), Some(by)) => writeln!(f, "{pad}{} = {value}, by line {} ({})", decision.name, decision.tried[by].line + 1, decision.tried[by].rule.why)?,
                        _ => writeln!(f, "{pad}{}: no rule holds{}", decision.name, if decision.tried.is_empty() {" (none under this name)"} else {""})?,

                    }

                    for (i, tried) in decision.tried.iter().enumerate() {

                        let mark = if Some(i) == decision.by {"DECIDED"} else if tried.held() {"holds, overridden by a later line"} else {"does not hold"};

                        writeln!(f, "{pad}  line {} {} = {}: {mark} ({})", tried.line + 1, tried.rule.name, tried.rule.value, tried.rule.why)?;

                        for check in &tried.checks {

                            let tick = if check.held {"yes"} else {"NO"};

                            match (&check.when, &check.seen) {

                                (When::Rule {rule, ..}, Seen::Loop) => writeln!(f, "{pad}      rule {rule}: {tick}, it leads back to a rule being decided")?,
                                (When::Rule {rule, is}, Seen::Rule(inner)) => {

                                    let wants = if is.is_empty() {String::new()} else {format!(" (wants one of {})", is.iter().map(Value::to_string).collect::<Vec<_>>().join(", "))};

                                    writeln!(f, "{pad}      rule {rule} = {}: {tick}{wants}", inner.value().map_or("nothing".to_string(), Value::to_string))?;
                                    write(f, inner, depth + 2)?;

                                },
                                (When::Fact {fact, is, at_least, below}, Seen::Fact(read)) => {

                                    let wants: Vec<String> = [(!is.is_empty()).then(|| format!("one of {}", is.iter().map(Value::to_string).collect::<Vec<_>>().join(", "))), (*at_least).map(|n| format!("at least {n}")), (*below).map(|n| format!("below {n}"))].into_iter().flatten().collect();

                                    writeln!(f, "{pad}      fact {fact} = {}: {tick}{}", read.as_ref().map_or("unknown".to_string(), Value::to_string), if wants.is_empty() {" (known)".to_string()} else {format!(" (wants {})", wants.join(", "))})?;

                                },
                                _ => {},

                            }

                        }

                        let unasked = tried.rule.when.len() - tried.checks.len();

                        if unasked > 0 {writeln!(f, "{pad}      ({unasked} more not asked: an earlier one failed)")?;}

                    }

                    return std::fmt::Result::Ok(());

                }

                return write(f, self, 0);

            }

        }

    }

    mod verdict {

        use super::*;

        impl Verdict {

            pub fn allows(&self) -> bool {return self.decisions.iter().all(Decision::allows);}

            /// The decisions that said no.
            pub fn refused(&self) -> impl Iterator<Item = &Decision> {return self.decisions.iter().filter(|decision| !decision.allows());}

        }

        impl std::fmt::Display for Verdict {

            /// Allowed or refused, then each decision's trace in turn.
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                match self.allows() {

                    true => writeln!(f, "ALLOWED under {}", self.decisions.iter().map(|decision| decision.name.as_str()).collect::<Vec<_>>().join(" and "))?,
                    false => writeln!(f, "REFUSED by {}", self.refused().map(|decision| decision.name.as_str()).collect::<Vec<_>>().join(", "))?,

                }

                for decision in &self.decisions {write!(f, "{decision}")?;}

                return std::fmt::Result::Ok(());

            }

        }

    }

    mod helper {

        use super::*;
        
        impl Tried {
            
            pub fn held(&self) -> bool {return self.checks.len() == self.rule.when.len() && self.checks.iter().all(|check| check.held);}
        
        }

        impl Permit {

            /// The act's own name, as decided (the most specific with a line).
            pub fn name(&self) -> &str {return &self.verdict.decisions[0].name;}

            pub fn verdict(&self) -> &Verdict {return &self.verdict;}

            pub fn at(&self) -> Moment {return self.at;}

        }

        impl std::fmt::Display for Value {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                return match self {Value::Yes(yes) => write!(f, "{}", if *yes {"yes"} else {"no"}), Value::Number(n) => write!(f, "{n}"), Value::Word(word) => write!(f, "{word:?}")};

            }

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;
        use std::sync::atomic::{AtomicU32, Ordering as Atomic};

        fn rules(json: &str, offset: i64) -> Rules {return Rules::new(serde_json::from_str(json).unwrap(), offset);}

        fn facts(pairs: &[(&str, Value)]) -> impl Fn(&str) -> Option<Value> + use<> {

            let pairs: Vec<(String, Value)> = pairs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();

            return move |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());

        }

        const ORDERS: &str = r#"[
            {"name": "order.min_grade", "value": "B", "why": "grade B and above"},
            {"name": "order.min_grade", "value": "A", "when": [{"fact": "season", "is": ["peak"]}], "why": "grade A and above in the peak season"},
            {"name": "order.rush", "value": false, "why": "no rush orders"},
            {"name": "budget.below_cap", "value": true, "when": [{"fact": "spent", "below": 7190000}], "why": "the budget isn't spent yet"},
            {"name": "order.rush", "value": true, "when": [{"fact": "season", "is": ["peak"]}, {"rule": "budget.below_cap"}], "why": "rush orders in the peak season, while the budget lasts"}
        ]"#;

        #[test]
        fn the_last_line_that_holds_decides() {

            let rules = rules(ORDERS, 0);

            let normal = rules.decide("order.min_grade", facts(&[("season", Value::Word("quiet".into()))])).unwrap();
            let peak = rules.decide("order.min_grade", facts(&[("season", Value::Word("peak".into()))])).unwrap();

            assert_eq!(normal.value(), Some(&Value::Word("B".into())));
            assert_eq!(peak.value(), Some(&Value::Word("A".into())));
            assert_eq!(peak.tried.len(), 2, "both lines are in the trace, the overridden one too");
            assert!(peak.tried[0].held() && peak.by == Some(1));

        }

        #[test]
        fn a_rule_can_rest_on_another() {

            let rules = rules(ORDERS, 0);
            let peak = |spent: f64| facts(&[("season", Value::Word("peak".into())), ("spent", Value::Number(spent))]);

            assert!(rules.decide("order.rush", peak(350_000.0)).unwrap().allows());

            let capped = rules.decide("order.rush", peak(7_190_000.0)).unwrap();

            assert!(!capped.allows(), "at the cap the peak line no longer holds and the default no decides");
            assert!(matches!(&capped.tried[1].checks[1].seen, Seen::Rule(inner) if !inner.allows()));

            let text = capped.to_string();

            assert!(text.contains("order.rush = no, by line 3") && text.contains("fact spent = 7190000: NO (wants below 7190000)"), "{text}");

        }

        #[test]
        fn no_rule_is_a_no_and_a_permit_comes_only_from_a_yes() {

            let rules = rules(ORDERS, 0);

            assert!(!rules.decide("order.refund", facts(&[])).unwrap().allows());
            assert!(rules.permit(&["order.refund"], &[], facts(&[])).unwrap().is_err());

            let permit = rules.permit(&["order.rush"], &[], facts(&[("season", Value::Word("peak".into())), ("spent", Value::Number(1.0))])).unwrap().unwrap();

            assert_eq!(permit.name(), "order.rush");
            assert_eq!(permit.verdict().decisions[0].rule().unwrap().why, "rush orders in the peak season, while the budget lasts");
            assert!(permit.at() <= Moment::now());

        }

        #[test]
        fn facts_are_asked_once_and_only_when_needed() {

            let rules = rules(ORDERS, 0);
            let asked = AtomicU32::new(0);
            let count = |name: &str| {asked.fetch_add(1, Atomic::SeqCst); return (name == "season").then(|| Value::Word("closed".into()));};

            rules.decide("order.rush", count).unwrap();

            assert_eq!(asked.load(Atomic::SeqCst), 1, "season is read once; spent sits behind a failed condition and is never read");

        }

        const TILL: &str = r#"[
            {"name": "use", "value": true, "why": "base"},
            {"name": "use.till", "value": true, "why": "the till's own"},
            {"name": "use.till.refund", "value": false, "why": "never a refund"},
            {"name": "tag.spends:cash", "value": false, "why": "no cash"}
        ]"#;

        #[test]
        fn the_most_specific_name_with_a_line_decides_not_the_most_permissive() {

            let rules = rules(TILL, 0);
            let verdict = rules.verdict(&["use.till.refund", "use.till", "use"], &[], facts(&[])).unwrap();

            assert!(!verdict.allows(), "the narrower name's no is not skipped for the wider one's yes");
            assert_eq!(verdict.decisions[0].name, "use.till.refund");

            let fallback = rules.verdict(&["use.till.count", "use.till", "use"], &[], facts(&[])).unwrap();

            assert!(fallback.allows() && fallback.decisions[0].name == "use.till", "a name with no line of its own falls back to the next wider");
            assert!(rules.verdict(&["use.safe.open", "use.safe", "use"], &[], facts(&[])).unwrap().decisions[0].name == "use");

        }

        #[test]
        fn a_no_under_any_tag_refuses_whatever_the_name_says() {

            let rules = rules(TILL, 0);
            let verdict = rules.verdict(&["use.till.count", "use.till", "use"], &["tag.spends:cash"], facts(&[])).unwrap();

            assert!(!verdict.allows());
            assert_eq!(verdict.refused().map(|decision| decision.name.as_str()).collect::<Vec<_>>(), ["tag.spends:cash"]);
            assert!(verdict.to_string().starts_with("REFUSED by tag.spends:cash"), "{verdict}");
            assert!(rules.permit(&["use.till"], &["tag.spends:cash"], facts(&[])).unwrap().is_err());

        }

        #[test]
        fn one_fact_cache_serves_the_whole_verdict() {

            let rules = rules(r#"[{"name": "a", "value": true, "when": [{"fact": "x", "is": [true]}], "why": "t"}, {"name": "tag.b", "value": true, "when": [{"fact": "x", "is": [true]}], "why": "t"}]"#, 0);
            let asked = AtomicU32::new(0);
            let count = |_: &str| {asked.fetch_add(1, Atomic::SeqCst); return Some(Value::Yes(true));};

            assert!(rules.verdict(&["a"], &["tag.b"], count).unwrap().allows());
            assert_eq!(asked.load(Atomic::SeqCst), 1);

        }

        #[test]
        fn a_rule_can_rest_on_another_rules_value() {

            let rules = rules(r#"[
                {"name": "day.kind", "value": "market", "when": [{"fact": "weekday", "is": ["Tue"]}], "why": "the calendar"},
                {"name": "day.kind", "value": "stocktake", "when": [{"fact": "weekday", "is": ["Wed"]}], "why": "the calendar"},
                {"name": "order.min_grade", "value": "B", "why": "grade B and above"},
                {"name": "order.min_grade", "value": "A", "when": [{"rule": "day.kind", "is": ["market"]}], "why": "grade A on market days"}
            ]"#, 0);
            let on = |day: &str| facts(&[("weekday", Value::Word(day.into()))]);

            assert_eq!(rules.decide("order.min_grade", on("Tue")).unwrap().value(), Some(&Value::Word("A".into())));
            assert_eq!(rules.decide("order.min_grade", on("Wed")).unwrap().value(), Some(&Value::Word("B".into())), "another kind of day");
            assert_eq!(rules.decide("order.min_grade", on("Sun")).unwrap().value(), Some(&Value::Word("B".into())), "no kind at all");

            let text = rules.decide("order.min_grade", on("Wed")).unwrap().to_string();

            assert!(text.contains(r#"rule day.kind = "stocktake": NO (wants one of "market")"#), "{text}");

        }

        #[test]
        fn the_day_and_its_minutes_are_the_rules_own_counted_from_their_reset() {

            let rules = rules(r#"[{"name": "open", "value": true, "when": [{"fact": "time.weekday", "is": ["Tue"]}, {"fact": "time.minutes", "at_least": 5}], "why": "Tuesdays, after the first 5 minutes"}]"#, 2);
            let at = |text: &str| text.parse::<Moment>().unwrap();
            let none = |_: &str| None;

            // 2026-12-01 is a Tuesday; with the day turning at 02:00 UTC, 01:30 UTC is still Monday's
            assert!(!rules.decide_at(at("2026-12-01T01:30:00Z"), "open", none).unwrap().allows(), "Monday's last half hour");
            assert!(!rules.decide_at(at("2026-12-01T02:03:00Z"), "open", none).unwrap().allows(), "Tuesday's first 5 minutes");
            assert!(rules.decide_at(at("2026-12-01T02:05:00Z"), "open", none).unwrap().allows());
            assert!(rules.decide_at(at("2026-12-02T01:59:00Z"), "open", none).unwrap().allows(), "still Tuesday's, the next morning UTC");
            assert!(!rules.decide_at(at("2026-12-02T02:05:00Z"), "open", none).unwrap().allows(), "Wednesday's");

        }

        #[test]
        fn a_loop_does_not_hold() {

            let rules = rules(r#"[{"name": "a", "value": true, "when": [{"rule": "b"}], "why": "test"}, {"name": "b", "value": true, "when": [{"rule": "a"}], "why": "test"}]"#, 0);
            let decision = rules.decide("a", facts(&[])).unwrap();

            assert!(!decision.allows());
            assert!(decision.to_string().contains("leads back to a rule being decided"));

        }

        /// A set laid over a default decides only the names it speaks of: its yes stands against the default's no for that name, and every other
        /// refusal of the default still refuses, as a tag too.
        #[test]
        fn an_override_decides_only_the_names_it_has() {

            let default = rules(r#"[
                {"name": "hold", "value": true, "why": "anyone may"},
                {"name": "use", "value": true, "why": "base"},
                {"name": "tag.spends:cash", "value": false, "why": "no cash"},
                {"name": "audit.min_grade", "value": "A", "why": "grade A"}
            ]"#, 2);
            let branch = rules(r#"[
                {"name": "hold", "value": false, "when": [{"fact": "holder", "is": ["robot"]}], "why": "kept quiet"},
                {"name": "audit.min_grade", "value": "B", "why": "grade B here"}
            ]"#, 0);
            let both = default.overrides(&branch);
            let holder = |who: &str| facts(&[("holder", Value::Word(who.into()))]);

            // its own line refuses the robot; with no line of its own in force the name is a no, not the default's yes
            assert_eq!(both.decide("hold", holder("robot")).unwrap().rule().unwrap().why, "kept quiet");
            assert!(!both.decide("hold", holder("clerk")).unwrap().allows());
            assert_eq!(both.decide("audit.min_grade", facts(&[])).unwrap().word(), Some("B"));
            // names it says nothing of are the default's, a tag among them
            assert!(both.decide("use", facts(&[])).unwrap().allows());
            assert!(!both.verdict(&["use.till.refund", "use"], &["tag.spends:cash"], facts(&[])).unwrap().allows());
            assert!(both.permit(&["use"], &[], facts(&[])).unwrap().is_ok());
            assert_eq!((both.offset(), both.date("2026-12-01T01:30:00Z".parse().unwrap()).weekday().name()), (2, "Mon"), "the default's clock");
            // an empty set changes nothing, and neither does none; the two may be held in different ways
            assert!(default.overrides(&rules("[]", 0)).decide("hold", holder("robot")).unwrap().allows());
            assert!(Override::<&Rules, Box<Rules>>::new(&default, None).decide("hold", holder("robot")).unwrap().allows());
            assert_eq!(Override::new(&default, Some(Box::new(rules(r#"[{"name": "use", "value": false, "why": "boxed"}]"#, 0)))).decide("use", facts(&[])).unwrap().rule().unwrap().why, "boxed");

            // as the file has a set: its lines and its clock
            let read: Rules = serde_json::from_str(r#"{"offset": 2, "rules": [{"name": "hold", "value": true, "why": "base"}]}"#).unwrap();

            assert!(read.decide("hold", facts(&[])).unwrap().allows());
            assert_eq!(serde_json::to_value(&read).unwrap(), serde_json::json!({"offset": 2, "rules": [{"name": "hold", "value": true, "why": "base"}]}));

        }

    }

}

#[cfg(test)]
mod tests {

    use super::*;

    /// Held by every test in this file that starts a service, so they run one at a time: `service::stop_all` stops every service of the process, another test's too, and the scheduler's engines are services. One lock for all of them: a lock to each module would let a test of one stop the services of the other.
    pub static ONE: Mutex<()> = Mutex::new(());

}
