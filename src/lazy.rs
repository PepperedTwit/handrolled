//! Values built or loaded on first use, with `const` constructors so they can be statics. `LazyFile` is a
//! lazily resolved path with its parse and write functions; `LazyStruct`, `LazyLockStruct` (behind a lock)
//! and `LazyLive` (read again when the file changes, written only by `change`) hold a value loaded from one, and `LazyMut`
//! holds a value built by a function. `LazyAppendVec` and `LazyAppendMap` keep a `collections::AppendVec` or `AppendMap` in a file that is
//! only ever added to.

use super::*;
use collections::{AppendMap, AppendVec};
use std::path::*;

unsafe extern "C" {fn atexit(cb: extern "C" fn()) -> i32;}

pub type PathFn = fn() -> Attempt<PathBuf>;
pub type Read<T> = fn(&str) -> Attempt<T>;
pub type Write<T> = fn(&T) -> Attempt<String>;
pub type DropFn<T> = fn(*const T) -> Attempt<()>;
pub type LazyRwStruct<T> = LazyLockStruct<RwLock<T>>;

/// Where a `LazyFile` gets its path.
pub enum Init {Str(StaticStr), Path(TakeOnce<PathBuf>), Fn(PathFn)}

/// A value read from a file on first use and saved back to it when dropped.
pub struct LazyStruct<T> {state: OnceLock<T>, src: LazyFile<T>, drop: fn(&mut Self) -> Attempt<()>}

/// A value read from a file on first use and kept behind a lock `L`, so it can be changed, saved and reloaded through `&self`.
pub struct LazyLockStruct<L: Lock> {state: OnceLock<L>, src: LazyFile<L::Item>, drop: fn(&mut Self) -> Attempt<()>}

/// A value built by a function on first access and kept behind an `RwLock`.
pub struct LazyMut<T> {once: OnceLock<RwLock<T>>, init: fn() -> Attempt<T>,  drop: OnceLock<DropFn<LazyMut<T>>>}

/// A file kept in memory: read again when it changes on disk, and written only by `change`.
pub struct LazyLive<T> {src: LazyFile<T>, bck: OnceLock<PathBuf>, now: std::sync::Mutex<lazy_live::Now<T>>}

/// A file path, resolved on first use, with the functions that parse and write the file's contents.
pub struct LazyFile<T> {path: OnceLock<PathBuf>, init: Init, read: Read<T>, write: Write<T>}

/// An `AppendVec` kept in memory and in a file that is only appended to: read by replaying the file on first use, and changed through an `AppendGuard`.
pub struct LazyAppendVec<K,V> {state: OnceLock<RwLock<AppendVec<K,V>>>, src: LazyFile<AppendVec<K,V>>}

/// An `AppendMap` kept in memory and in a file that is only appended to: read by replaying the file on first use, and changed through a `DiffGuard`.
pub struct LazyAppendMap<K,V> {state: OnceLock<RwLock<AppendMap<K,V>>>, src: LazyFile<AppendMap<K,V>>}

mod lazy_struct {

    use super::*;

    impl<T> LazyStruct<T> {

        /// Nothing is read until first use. Saves on drop if the state was loaded (see `with_custom_drop`).
        pub const fn new(path: impl [const] Into<Init>, read: Read<T>, write: Write<T>) -> Self {

            return Self {
                
                state: OnceLock::new(),
                src: LazyFile::new(path, read, write),
                drop: |this| {

                    let Some(inner) = this.state.take() else {return Ok(());};

                    return this.src.write(&inner);

                },

            };

        }

        pub const fn with_custom_serialization(mut self, write: Write<T>) -> Self {self.src.write = write; return self;}

        pub const fn with_custom_drop(mut self, drop: fn(&mut Self) -> Attempt<()>) -> Self {self.drop = drop; return self;}

        pub fn get(&self) -> Attempt<&T> {

            return Ok(self.state.get_or_try_init::<_,Fail>(|| {

                Result::Ok(self.src.read_existing()?)

            })?);

        }
        
        pub fn get_or_default(&self) -> &T where T: Default {

            return self.state.get_or_init(|| {

                match self.src.read() {

                    Ok(Some(state)) => state,

                    Ok(None) => T::default(),

                    Err(err) => {err.eprint(); T::default()},

                }

            });
        
        }

        pub const fn file(&self) -> &LazyFile<T> {return &self.src;}

        /// Mutable access that saves when the guard drops.
        pub fn save_guard(&mut self) -> Attempt<SaveGuard<'_,&mut T>> {

            let state = self.state.get_mut_or_try_init::<_,Fail>(|| {

                Result::Ok(self.src.read_existing()?)

            })?;

            return Ok(state.as_save_guard(self.src.path()?, self.src.write));

        }

    }

    impl<T> Drop for LazyStruct<T> {

        fn drop(&mut self) {

            if let Err(e) = (self.drop)(self) {

                e.msg_append("\nlazy_struct: failed to save")
                    .append_path(self.src.path_or_unknown())
                    .eprint();

            }

        }

    }

}

mod lazy_lock_struct {

    use super::*;

    impl<L: Lock> LazyLockStruct<L> {
        
        pub const fn new(path: impl [const] Into<Init>, read: Read<L::Item>, write: Write<L::Item>) -> Self {

            return Self {
                
                state: OnceLock::new(),
                src: LazyFile::new(path, read, write),
                drop: |this| {

                    let Some(inner) = this.state.take() else {return Ok(());};

                    return this.src.write(&inner.write_guard());

                },

            };

        }

        pub const fn with_custom_serialization(mut self, write: Write<L::Item>) -> Self {self.src.write = write; return self;}

        pub const fn with_custom_drop(mut self, drop: fn(&mut Self) -> Attempt<()>) -> Self {self.drop = drop; return self;}

        pub const fn file(&self) -> &LazyFile<L::Item> {return &self.src;}

        /// Mutable access that does not touch the file.
        pub fn write_guard(&self) -> Attempt<L::WG<'_>> {return Ok(self.lock()?.write_guard());}

        /// Mutable access that saves when the guard drops.
        pub fn save_guard(&self) -> Attempt<L::SG<'_>> {return Ok(self.lock()?.save_guard(self.src.path()?, self.src.write));}
        
        pub fn reload(&self) -> Attempt<()> {

            let state = self.src.read_existing()?;

            *self.write_guard()? = state;

            return Ok(());

        }

        fn lock(&self) -> Attempt<&L> {

            return Ok(self.state.get_or_try_init::<_,Fail>(|| 
                
                Result::Ok(L::new(self.src.read_existing()?)))?
            
            );

        }

    }

    /// What a `MuVarPause` inside a lazy struct lets through, and no more: waiting on its value and closing it. The lock itself stays inside.
    impl<T> LazyLockStruct<MuVarPause<T>> {

        /// As `MuVarPause::wait_until`; an `Err` if the value can't be built from its file.
        pub fn wait_until(&self, ready: impl Fn(&T) -> bool) -> Attempt<Waited<PauseGuard<'_,T>>> {
            
            return Ok(self.lock()?.wait_until(ready));
        
        }

        /// As `wait_until`, giving up after `timeout`.
        pub fn wait_until_for(&self, timeout: std::time::Duration, ready: impl Fn(&T) -> bool) -> Attempt<Waited<PauseGuard<'_,T>>> {
            
            return Ok(self.lock()?.wait_until_for(timeout, ready));
        
        }

        /// For good: every waiter wakes with `Waited::Closed`; `write_guard` still works.
        pub fn close(&self) -> Attempt<()> {return Ok(self.lock()?.close());}

        pub fn is_closed(&self) -> Attempt<bool> {return Ok(self.lock()?.is_closed());}

    }

    impl<L: Lock> LazyLockStruct<L> where L::Item: Json {

        pub const fn json(path: impl [const] Into<Init>) -> Self {

            return Self::new(

                path,
                |str| Ok(serde_json::from_str(str)?),
                |data| Ok(serde_json::to_string_pretty(data)?),
            
            );
        
        }

    }

    impl<L: ReadLock> LazyLockStruct<L> {

        pub fn get(&self) -> Attempt<L::RG<'_>> {return Ok(self.lock()?.read_guard());}
        
        pub fn get_or_default(&self) -> L::RG<'_> where L: Default {

            return self.state.get_or_init(|| {

                match self.src.read() {

                    Ok(Some(state)) => L::new(state),

                    Ok(None) => Default::default(),

                    Err(err) => {err.eprint(); Default::default()},

                }

            }).read_guard();
        
        }

    }

    impl<L: Lock> Drop for LazyLockStruct<L> {

        fn drop(&mut self) {

            if let Err(e) = (self.drop)(self) {

                e.msg_append("\nlazy_struct: failed to save")
                    .append_path(self.src.path_or_unknown())
                    .eprint();

            }

        }

    }

}

mod lazy_live {

    use super::*;
    #[cfg(unix)] 
    use std::os::unix::fs::MetadataExt;
    use std::sync::Arc;

    /// What tells one version of a file from the next without reading it: a rename-save gives a new inode even when the time and size match (off Unix the inode is not read, so only the time and size tell).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Stamp {modified: std::time::SystemTime, len: u64, inode: u64}
    /// The last good read with the stamp it was taken at, the stamp of a version that failed to read (so a broken file is reported once rather than on every `get`), and when the file was last looked at.
    pub struct Now<T> {
        
        good: Option<(Stamp, Arc<T>)>,
        bad: Option<Option<Stamp>>,
        looked: Option<std::time::Instant>
    
    }

    impl<T> LazyLive<T> {

        /// Nothing is read until first use. With only a reader, `change` is refused.
        pub const fn new(path: impl [const] Into<Init>, read: Read<T>) -> Self {

            return Self {
                
                src: LazyFile::new(path, read, |_| Err!("LazyLive is read-only")),
                bck: OnceLock::new(),
                now: Mutex::new(Now::default())
            
            };

        }

        pub const fn json(path: impl [const] Into<Init>) -> Self where T: Json {

            return Self {src: LazyFile::json(path), bck: OnceLock::new(), now: Mutex::new(Now::default())};

        }

        pub const fn file(&self) -> &LazyFile<T> {return &self.src;}

        /// How often the file is looked at: an edit on disk is seen within this, and between looks a `get` costs no system call at all.
        pub const LOOK: std::time::Duration = std::time::Duration::from_secs(1);

        /// The file as of its last good read, read again when its stamp has moved.
        ///
        /// An edit can take up to `LOOK` to be seen, and a re-read that fails keeps the last good value (with no good read yet, the failure is the error).
        pub fn get(&self) -> Attempt<Arc<T>> {

            let mut now = self.now.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

            if let Some((_, value)) = &now.good && now.looked.is_some_and(|looked| looked.elapsed() < Self::LOOK) {return Ok(value.clone());}

            now.looked = Some(std::time::Instant::now());

            let path = self.src.path()?;
            let stamp = Stamp::new(path);

            if let Some((seen, value)) = &now.good && Some(*seen) == stamp {return Ok(value.clone());}

            // a missing file is a version too (no stamp), so it is reported once like a broken one
            if let Some((_, value)) = &now.good && now.bad == Some(stamp) {return Ok(value.clone());}

            let read = std::fs::read_to_string(path)
                .as_attempt()
                .and_then(|string| Ok(((self.src.read)(&string)?, string)))
                .append_path(path);

            match read {

                Ok((value, bytes)) => {

                    let value = Arc::new(value);

                    if let Some(stamp) = stamp {now.good = Some((stamp, value.clone()));}

                    now.bad = None;

                    let bck = self.bck.get_or_init(|| path.as_bck().into());

                    bck.as_io().save(bytes).append_path(bck).eprint();

                    return Ok(value);

                },

                Err(e) => match &now.good {

                    Some((_, value)) => {

                        let value = value.clone();

                        now.bad = Some(stamp);

                        // let go first: what is told may be handed to a hook, which is the caller's code and may look at this file
                        drop(now);

                        e.msg_append("\nlazy_live: kept the last good read").eprint();

                        return Ok(value);

                    },

                    None => return Err(e),

                },

            }

        }

        /// Reads the file as it is now, applies `change` and writes it back, one at a time; `get` gives the new value at once.
        ///
        /// Nothing is altered if a step fails or `change` panics. From inside: no `get` of this one, no `change` on the same file.
        pub fn change<R>(&self, change: impl FnOnce(&mut T) -> R) -> Attempt<R> where T: 'static {

            let mut output = None;

            self.change_map(|value| {output = Some(change(value)); &()})?;

            return match output {
                
                Some(output) => Ok(output),
                None => Err!("LazyLive::change: the change was not made")
            
            };

        }

        /// As `change`, handing back what `change` gives as a part of the value now kept, not a copy of it.
        pub fn change_map<R: ?Sized + 'static>(&self, change: impl for<'b> FnOnce(&'b mut T) -> &'b R) -> Attempt<ArcMap<T,R>> where T: 'static {

            // One lock a file, by its real path: two `LazyLive`s may stand on one file, and other files are not held up.
            static CHANGING: std::sync::Mutex<BTreeMap<PathBuf, Arc<std::sync::Mutex<()>>>> = std::sync::Mutex::new(BTreeMap::new());

            let given = self.src.path()?;
            // the real file is locked and written, so a link stays a link; a missing one goes by the path given
            let path = std::fs::canonicalize(given).unwrap_or_else(|_| given.into());
            let file = CHANGING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).entry(path.clone()).or_default().clone();
            let _one = file.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let mut now = self.now.lock().unwrap_or_else(|poisoned| poisoned.into_inner());

            // from the file, not from memory: an edit made by hand since the last look is kept
            let Some(value) = self.src.read().append_path(given)? else {return Err!("no file at {}", given.display())};
            let part = ReadMap::map_mut(value, change);
            let text = (self.src.write)(part.parent())?;

            path.as_io().save(&text)?;

            // kept with the stamp of what was just written, so `get` serves it at once and does not read it back
            now.reset(|| Stamp::new(&path).map(|stamp| (stamp, part.parent().clone())));

            let bck = self.bck.get_or_init(|| given.as_bck().into());

            bck.as_io().save(text).append_path(bck).eprint();

            return Ok(part);

        }

    }

    mod helper {

        use super::*;

        impl<T> Now<T> {

            pub const fn default() -> Self {return Self {good: None, bad: None, looked: None};}

            pub fn reset(&mut self, f: impl FnOnce() -> Option<(Stamp, Arc<T>)>) {

                self.bad = None;
                self.looked = Some(std::time::Instant::now());
                self.good = f();

            }

        }

        impl Stamp {

            /// None for a file that is not there.
            pub fn new(path: &Path) -> Option<Self> {

                let meta = std::fs::metadata(path).ok()?;

                return Some(Stamp {

                    modified: meta.modified().ok()?,
                    len: meta.len(),
                    #[cfg(unix)] inode: meta.ino(),
                    #[cfg(not(unix))] inode: 0

                });

            }

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        fn dir(name: &str) -> PathBuf {return std::env::temp_dir().join(format!("util_lazy_live_{name}_{}", std::process::id()));}

        /// A new modified time a whole second on, as some file systems keep no finer.
        fn later() {std::thread::sleep(std::time::Duration::from_millis(1100));}

        #[test]
        fn an_edit_on_disk_is_read_and_the_same_file_is_not() {

            let file = dir("edit").join("rules.json");

            std::fs::create_dir_all(dir("edit")).unwrap();
            std::fs::write(&file, "[1]").unwrap();

            let live = LazyLive::<Vec<u32>>::json(file.clone());
            let first = live.get().unwrap();

            assert_eq!(*first, [1]);
            assert!(Arc::ptr_eq(&first, &live.get().unwrap()), "an unchanged file is served from memory");

            later();
            std::fs::write(&file, "[1, 2]").unwrap();

            assert_eq!(*live.get().unwrap(), [1, 2]);
            assert_eq!(*first, [1], "a value already handed out is not changed under its holder");

            std::fs::remove_dir_all(dir("edit")).unwrap();

        }

        #[test]
        fn an_edit_within_a_look_is_seen_once_it_has_passed() {

            let file = dir("look").join("rules.json");

            std::fs::create_dir_all(dir("look")).unwrap();
            std::fs::write(&file, "[1]").unwrap();

            let live = LazyLive::<Vec<u32>>::json(file.clone());

            assert_eq!(*live.get().unwrap(), [1]);

            // a new file over the old, so the stamp would move at once
            std::fs::write(dir("look").join("next.json"), "[2]").unwrap();
            std::fs::rename(dir("look").join("next.json"), &file).unwrap();

            assert_eq!(*live.get().unwrap(), [1], "within the look, memory is served without looking");

            later();

            assert_eq!(*live.get().unwrap(), [2], "after it, the edit is seen");

            std::fs::remove_dir_all(dir("look")).unwrap();

        }

        #[test]
        fn a_rename_save_is_seen_even_with_the_same_time_and_size() {

            let file = dir("rename").join("rules.json");
            let other = dir("rename").join("next.json");

            std::fs::create_dir_all(dir("rename")).unwrap();
            std::fs::write(&file, "[1]").unwrap();

            let live = LazyLive::<Vec<u32>>::json(file.clone());

            assert_eq!(*live.get().unwrap(), [1]);

            // as an editor saves: a new file renamed over the old, its time set to the old one's
            std::fs::write(&other, "[2]").unwrap();
            std::fs::File::options().write(true).open(&other).unwrap().set_modified(std::fs::metadata(&file).unwrap().modified().unwrap()).unwrap();
            std::fs::rename(&other, &file).unwrap();
            later();

            assert_eq!(*live.get().unwrap(), [2]);

            std::fs::remove_dir_all(dir("rename")).unwrap();

        }

        #[test]
        fn a_broken_edit_keeps_the_last_good_read_and_a_fix_is_read() {

            let file = dir("broken").join("rules.json");

            std::fs::create_dir_all(dir("broken")).unwrap();
            std::fs::write(&file, "[1]").unwrap();

            let live = LazyLive::<Vec<u32>>::json(file.clone());

            assert_eq!(*live.get().unwrap(), [1]);

            later();
            std::fs::write(&file, "[1,").unwrap();

            assert_eq!(*live.get().unwrap(), [1]);
            assert_eq!(*live.get().unwrap(), [1], "asked again, the broken version is not read again");

            later();
            std::fs::write(&file, "[3]").unwrap();

            assert_eq!(*live.get().unwrap(), [3]);

            std::fs::remove_file(&file).unwrap();

            assert_eq!(*live.get().unwrap(), [3], "a file that went keeps the last good read");
            assert_eq!(*live.get().unwrap(), [3], "asked again, a missing file is not read again");

            std::fs::remove_dir_all(dir("broken")).unwrap();

        }

        #[test]
        fn the_backup_holds_the_last_good_text_exactly() {

            let file = dir("backup").join("rules.json");
            let bck = dir("backup").join("rules.json.bck");

            std::fs::create_dir_all(dir("backup")).unwrap();
            std::fs::write(&file, "[1,   2]").unwrap();

            let live = LazyLive::<Vec<u32>>::json(file.clone());

            live.get().unwrap();
            assert_eq!(std::fs::read_to_string(&bck).unwrap(), "[1,   2]", "the text as written, not written again from the value");

            later();
            std::fs::write(&file, "[1,").unwrap();
            live.get().unwrap();
            assert_eq!(std::fs::read_to_string(&bck).unwrap(), "[1,   2]", "a broken edit never reaches the backup");

            std::fs::remove_dir_all(dir("backup")).unwrap();

        }

        #[test]
        fn a_backup_that_cant_be_written_does_not_fail_the_read() {

            let file = dir("nobackup").join("rules.json");

            std::fs::create_dir_all(dir("nobackup").join("rules.json.bck")).unwrap();
            std::fs::write(&file, "[7]").unwrap();

            // a folder where the backup would go, so its save fails
            assert_eq!(*LazyLive::<Vec<u32>>::json(file.clone()).get().unwrap(), [7]);

            std::fs::remove_dir_all(dir("nobackup")).unwrap();

        }

        #[test]
        fn with_no_good_read_yet_the_failure_is_the_error() {

            let file = dir("missing").join("rules.json");
            let live = LazyLive::<Vec<u32>>::json(file.clone());

            assert!(live.get().is_err(), "no file");

            std::fs::write(&file, "[4]").unwrap();

            assert_eq!(*live.get().unwrap(), [4], "the first read is tried again");

            std::fs::remove_dir_all(dir("missing")).unwrap();

        }

        #[test]
        fn as_a_static() {

            fn path() -> Attempt<PathBuf> {return Ok(dir("static").join("rules.json"));}

            static RULES: LazyLive<Vec<u32>> = LazyLive::json(path as PathFn);

            std::fs::create_dir_all(dir("static")).unwrap();
            std::fs::write(path().unwrap(), "[5]").unwrap();

            assert_eq!(*RULES.get().unwrap(), [5]);
            assert_eq!((RULES.change(|rules| {rules.push(6); rules.len()}).unwrap(), &RULES.get().unwrap()[..]), (2, &[5, 6][..]));

            std::fs::remove_dir_all(dir("static")).unwrap();

        }

        #[test]
        fn a_change_starts_from_the_file_and_is_what_get_gives_at_once() {

            let file = dir("change").join("rules.json");

            std::fs::create_dir_all(dir("change")).unwrap();
            std::fs::write(&file, "[1]").unwrap();

            let live = LazyLive::<Vec<u32>>::json(file.clone());

            assert_eq!(*live.get().unwrap(), [1]);

            // an edit by hand, inside the look: memory still says [1], and the change must not write that back over it
            std::fs::write(&file, "[1, 2]").unwrap();

            assert_eq!((&live.get().unwrap()[..], live.change(|rules| rules.push(3)).unwrap()), (&[1][..], ()));
            assert_eq!((&live.get().unwrap()[..], serde_json::from_str::<Vec<u32>>(&std::fs::read_to_string(&file).unwrap()).unwrap()), (&[1, 2, 3][..], vec![1, 2, 3]));

            // what `change_map` gives back is a part of the value now kept, not a copy of it
            let last = live.change_map(|rules| {rules.push(4); rules.last().unwrap()}).unwrap();
            let kept = live.get().unwrap();

            assert!(*last == 4 && std::ptr::eq(&*last, &kept[3]) && Arc::ptr_eq(last.parent(), &kept));

            // and what it kept is the file's own version: the next look reads nothing again

            later();

            assert!(Arc::ptr_eq(&kept, &live.get().unwrap()));

            std::fs::remove_dir_all(dir("change")).unwrap();

        }

        #[test]
        fn changes_from_two_threads_and_two_handles_on_one_file_lose_nothing() {

            let file = dir("changes").join("list.json");

            std::fs::create_dir_all(dir("changes")).unwrap();
            std::fs::write(&file, "[]").unwrap();

            // two handles on one file, the second by another path to it where there are links
            #[cfg(unix)] let other = {std::os::unix::fs::symlink(dir("changes"), dir("changes_link")).unwrap(); dir("changes_link").join("list.json")};
            #[cfg(not(unix))] let other = file.clone();

            let (first, second) = (LazyLive::<Vec<u32>>::json(file.clone()), LazyLive::<Vec<u32>>::json(other));

            std::thread::scope(|scope| {

                for (thread, live) in [&first, &first, &second, &second].into_iter().enumerate() {

                    scope.spawn(move || for step in 0..25 {live.change(|list| list.push(thread as u32 * 100 + step)).unwrap();});

                }

            });

            let mut list: Vec<u32> = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();

            list.sort();

            assert_eq!(list, (0..4).flat_map(|thread| (0..25).map(move |step| thread * 100 + step)).collect::<Vec<u32>>());

            // a change to another file is not held up by one under way: made from inside it, it returns
            let apart = LazyLive::<Vec<u32>>::json(dir("changes").join("apart.json"));

            std::fs::write(dir("changes").join("apart.json"), "[]").unwrap();

            assert_eq!(first.change(|_| apart.change(|list| {list.push(1); list.len()})).unwrap().unwrap(), 1);

            #[cfg(unix)] std::fs::remove_file(dir("changes_link")).unwrap();
            std::fs::remove_dir_all(dir("changes")).unwrap();

        }

        #[test]
        fn a_change_that_cannot_be_made_leaves_the_file_and_the_value_as_they_were() {

            let file = dir("unchanged").join("rules.json");

            std::fs::create_dir_all(dir("unchanged")).unwrap();
            std::fs::write(&file, "[1]").unwrap();

            let live = LazyLive::<Vec<u32>>::json(file.clone());

            assert_eq!(*live.get().unwrap(), [1]);

            // a file that does not read
            std::fs::write(&file, "not a list").unwrap();

            assert!(matches!(live.change(|rules| rules.push(2)), Err(fail) if fail.msg().contains("expected") && fail.msg().contains("rules.json")), "what did not read, and in which file");
            assert_eq!((std::fs::read_to_string(&file).unwrap(), &live.get().unwrap()[..]), ("not a list".to_string(), &[1][..]));
            assert!(matches!(LazyLive::<Vec<u32>>::json(file.clone()).get(), Err(fail) if fail.msg().contains("expected") && fail.msg().contains("rules.json")), "as a first read that fails says");

            // no file at all
            std::fs::remove_file(&file).unwrap();

            assert!(matches!(live.change(|rules| rules.push(2)), Err(fail) if fail.msg().contains("rules.json")) && !file.exists() && *live.get().unwrap() == [1], "and the failure names the file");

            // a change that panics
            std::fs::write(&file, "[1]").unwrap();

            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| live.change(|rules| {rules.push(2); panic!("a change panicked (a test)");}))).is_err());
            assert_eq!((std::fs::read_to_string(&file).unwrap(), live.change(|rules| rules.len()).unwrap()), ("[1]".to_string(), 1), "and the next change is not held up by it");

            // one given only a reader
            let read_only = LazyLive::<Vec<u32>>::new(file.clone(), |text| Ok(serde_json::from_str(text)?));

            assert!(matches!(read_only.change(|rules| rules.push(2)), Err(fail) if fail.msg().contains("read-only")) && *read_only.get().unwrap() == [1]);

            std::fs::remove_dir_all(dir("unchanged")).unwrap();

        }

    }

}

mod lazy_file {

    use super::*;

    impl<T> LazyFile<T> {

        pub const UNKNOWN: StaticStr = StaticStr::new("_unknown_");

        /// If a function passed as the path is rejected, cast it with `as PathFn`.
        pub const fn new(path: impl [const] Into<Init>, read: Read<T>, write: Write<T>) -> Self {

            return Self {path: OnceLock::new(), read, write, init: path.into()};

        }

        /// Resolved once and kept, a failed `PathFn` being tried again on the next call; the parent folder is ensured on every call, so it comes back if it was deleted in the meantime.
        pub fn path(&self) -> Attempt<&Path> {

            let path = self.path.get_or_try_init::<_,Fail>(|| {

                return Result::Ok(match &self.init {

                    // This closure runs to completion once, so the take can only come up empty if `path` is already set.
                    Init::Path(path) => match path.take() {

                        Some(path) => path,

                        None => return Result::Err(Fail!("LazyFile: path already taken")),

                    },

                    Init::Str(path) => PathBuf::from(path.str),

                    Init::Fn(init) => init()?,

                });

            })?;

            if let Some(dir) = path.parent() && !dir.as_os_str().is_empty() {
                    
                std::fs::create_dir_all(dir)?;
            
            }

            return Ok(path);

        }

        /// The path, for a message: one that can't be worked out is told, and stands as "_unknown_".
        pub fn path_or_unknown(&self) -> &Path {

            return match self.path().eprint() {

                Some(path) => path,
                None => Path::new(Self::UNKNOWN.as_str()),

            };

        }

        /// `None` if there is no file; an error if it doesn't parse.
        pub fn read(&self) -> Attempt<Option<T>> {

            let path = self.path()?;

            if path.exists() == false {return Ok(None);}
            
            return Ok(Some(((self.read)(&std::fs::read_to_string(path)?))?));
        
        }

        /// As `read`, for a file that has to be there: none is an error.
        pub fn read_existing(&self) -> Attempt<T> {

            return match self.read()? {
                
                Some(data) => Ok(data),
                None => Err!("no file at {}", self.path()?.display())
            
            };

        }

        pub fn read_string(&self) -> Attempt<String> {return Ok(std::fs::read_to_string(self.path()?)?);}

        /// Replaces the whole file, atomically. Parent directories are created.
        pub fn write(&self, data: &T) -> Attempt<()> {return self.save_text(&(self.write)(data)?);}

        /// Empties the file.
        pub fn reset(&self) -> Attempt<()> {return self.save_text("");}

        pub fn backup(&self) -> Attempt<()> {

            let path = self.path()?;

            if path.exists() {std::fs::copy(path, path.as_bck())?;}

            return Ok(());

        }

        fn save_text(&self, text: &str) -> Attempt<()> {return self.path()?.as_io().save(text);}

    }

    impl<T: Default> LazyFile<T> {

        pub fn read_or_default(&self) -> Attempt<T> {

            return Ok(self.read()?.unwrap_or_default());

        }

    }

    impl<T: Json> LazyFile<T> {

        pub const fn json(path: impl [const] Into<Init>) -> Self {

            return Self::new(

                path,
                |str| Ok(serde_json::from_str(str)?),
                |data| Ok(serde_json::to_string_pretty(data)?),
            
            );
        
        }

    }

    const impl From<&'static str> for Init {fn from(s: &'static str) -> Init {return Init::Str(StaticStr::new(s));}}
    const impl From<StaticStr> for Init {fn from(s: StaticStr) -> Init {return Init::Str(s);}}
    const impl From<PathFn> for Init {fn from(f: PathFn) -> Init {return Init::Fn(f);}}
    const impl From<PathBuf> for Init {fn from(p: PathBuf) -> Init {return Init::Path(TakeOnce::new(p));}}

    #[cfg(test)]
    mod tests {

        use super::*;

        fn dir(name: &str) -> PathBuf {return std::env::temp_dir().join(format!("util_lazy_{name}_{}", std::process::id()));}

        fn path() -> Attempt<PathBuf> {return Ok(dir("file").join("sub/Save.json"));}

        #[test]
        fn json_write_read_round_trip() {

            static SAVE: LazyFile<Vec<(String, u32)>> = LazyFile::json(path as PathFn);

            assert!(SAVE.read().unwrap().is_none(), "no file is no value");
            assert!(SAVE.read_existing().is_err(), "and an error where one has to be there");

            SAVE.write(&vec![("a".into(), 1), ("b".into(), 2)]).unwrap();
            assert_eq!(SAVE.read().unwrap(), Some(vec![("a".into(), 1), ("b".into(), 2)]));

            SAVE.write(&vec![]).unwrap();
            assert_eq!(SAVE.read().unwrap(), Some(vec![]));

            SAVE.reset().unwrap();
            assert!(SAVE.read().is_err(), "empty file isn't JSON");

            std::fs::remove_dir_all(dir("file")).unwrap();

        }

        #[test]
        fn bad_json_is_an_error() {

            let file = dir("bad").join("bad.json");
            std::fs::create_dir_all(dir("bad")).unwrap();
            std::fs::write(&file, "{not json").unwrap();

            let json = LazyFile::<Vec<u8>>::json(file);

            assert!(json.read().is_err());

            std::fs::remove_dir_all(dir("bad")).unwrap();

        }

        #[test]
        fn lazy_struct_defaults_then_saves_on_guard_and_drop() {

            let file = dir("struct").join("state.json");

            let read: Read<Vec<u32>> = |s| Ok(serde_json::from_str(s)?);
            let write: Write<Vec<u32>> = |v| Ok(serde_json::to_string(v)?);

            {

                let mut lazy = LazyStruct::new(file.clone(), read, write);
                assert!(lazy.get_or_default().is_empty());

                lazy.save_guard().unwrap().push(1);
                assert_eq!(std::fs::read_to_string(&file).unwrap(), "[1]");

                lazy.save_guard().unwrap().set_save(false).push(2);
                assert_eq!(std::fs::read_to_string(&file).unwrap(), "[1]");

            }

            assert_eq!(LazyStruct::new(file.clone(), read, write).get().unwrap(), &vec![1, 2]);

            std::fs::remove_dir_all(dir("struct")).unwrap();

        }

        #[test]
        fn a_failed_path_fn_is_retried() {

            static TRIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

            fn flaky() -> Attempt<PathBuf> {

                if TRIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {return Err!("not yet");}

                return Ok(dir("retry").join("x.json"));

            }

            static FILE: LazyFile<Vec<u8>> = LazyFile::json(flaky as PathFn);

            assert!(FILE.path().is_err());
            assert_eq!(FILE.path().unwrap(), dir("retry").join("x.json"));
            assert!(dir("retry").is_dir());

            std::fs::remove_dir_all(dir("retry")).unwrap();

        }

        #[test]
        fn lazy_lock_struct_as_a_static() {

            fn path() -> Attempt<PathBuf> {return Ok(dir("lock").join("state.json"));}

            static STATE: LazyLockStruct<RwLock<Vec<u32>>> = LazyLockStruct::new(

                path as PathFn,
                |s| Ok(serde_json::from_str(s)?),
                |v| Ok(serde_json::to_string(v)?),

            );

            let file = path().unwrap();

            assert!(STATE.get().is_err(), "no file yet");

            std::fs::create_dir_all(dir("lock")).unwrap();
            std::fs::write(&file, "[1, 2]").unwrap();
            assert_eq!(*STATE.get().unwrap(), [1, 2], "the failed first load was retried");

            // write_guard changes memory only; save_guard writes the file when it drops.
            STATE.write_guard().unwrap().push(3);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "[1, 2]");

            STATE.save_guard().unwrap().push(4);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "[1,2,3,4]");

            // reload takes the file as it is, and doesn't rewrite it.
            std::fs::write(&file, "[ 9 ]").unwrap();
            STATE.reload().unwrap();
            assert_eq!(*STATE.get().unwrap(), [9]);
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "[ 9 ]");

            // a failed reload keeps the old state.
            std::fs::write(&file, "{not json").unwrap();
            assert!(STATE.reload().is_err());
            assert_eq!(*STATE.get().unwrap(), [9]);

            std::fs::remove_dir_all(dir("lock")).unwrap();

        }

    }

}

mod lazy_mut {

    use super::*;

    impl<T> LazyMut<T> {

        pub const fn new(init: fn() -> Attempt<T>) -> Self {

            return Self {once: OnceLock::new(), drop: OnceLock::new(), init};

        }

        pub const fn empty() -> Self where T: Default {return Self::new(|| Ok(T::default()));}

        pub fn is_init(&self) -> bool {return self.once.get().is_some();}

        /// Panics if the value fails to build (the build is then retried on the next access).
        pub fn read_guard(&self) -> RwLockReadGuard<'_,T> {return self.__get().read_guard();}

        /// Panics if the value fails to build (the build is then retried on the next access).
        pub fn write_guard(&self) -> RwLockWriteGuard<'_,T> {return self.__get().write_guard();}

        pub fn try_read_guard(&self) -> Attempt<RwLockReadGuard<'_,T>> {return Ok(self.__try_get()?.read_guard());}

        pub fn try_write_guard(&self) -> Attempt<RwLockWriteGuard<'_,T>> {return Ok(self.__try_get()?.write_guard());}

        pub fn map<U: ?Sized>(&self, f: impl FnOnce(&T) -> Attempt<&U>) -> Attempt<ReadMap<'_,RwLockReadGuard<'_,T>,U>> {return self.read_guard().map_try(f);}

        pub fn map_mut<U: ?Sized>(&self, f: impl FnOnce(&mut T) -> Attempt<&mut U>) -> Attempt<WriteMap<'_,RwLockWriteGuard<'_,T>,U>> {return self.write_guard().map_try(f);}

        /// Replaces the current value with the provided one, returning the old value.
        pub fn set(&self, value: T) -> T {return std::mem::replace(&mut *self.write_guard(), value);}

        fn __get(&self) -> &RwLock<T> {

            return match self.__try_get() {

                Ok(lock) => lock,

                Err(fail) => panic!("LazyMut failed to initialise: {}", fail.show()),

            };

        }

        fn __try_get(&self) -> Attempt<&RwLock<T>> {

            return Ok(self.once.get_or_try_init(|| Result::<_,Fail>::Ok(RwLock::new((self.init)()?)))?);

        }

    }

    impl<T> std::ops::Deref for LazyMut<T> {type Target = RwLock<T>; fn deref(&self) -> &Self::Target {return self.__get();}}

    mod functions {

        use super::*;

        extern "C" fn run_all_cleanups() {

            let mut guard = FNS.lazy.write_guard();

            for cleanup in guard.drain(..) {

                cleanup().eprint();

            }

        }

        static FNS: Functions = Functions {

            lazy: LazyLock::new(|| {

                unsafe {atexit(run_all_cleanups)};

                return Mutex::new(Vec::new());

            })

        };

        struct Functions {pub lazy: LazyLock<Mutex<Vec<Box<dyn FnOnce() -> Attempt<()> + Send>>>>}

        impl<T: Send + Sync + 'static> LazyMut<T> {

            /// Runs `drop_fn` at process exit, since statics are never dropped; skipped if the value was never built, so exit doesn't build it. A second call is an error.
            pub fn set_static_drop(&'static self, drop_fn: DropFn<Self>) -> Attempt<()> {

                if self.drop.set(drop_fn).is_err() {return Err!("Static drop function already set for this LazyMut!");}

                FNS.lazy.write_guard().push(Box::new(move || match self.is_init() {

                    true => drop_fn(self),

                    false => Ok(()),

                }));

                return Ok(());

            }

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[test]
        fn builds_once_then_reads_writes_and_sets() {

            static CALLS: AtomicUsize = AtomicUsize::new(0);
            static V: LazyMut<Vec<i32>> = LazyMut::new(|| {CALLS.fetch_add(1, Ordering::Relaxed); Ok(vec![1])});

            assert!(!V.is_init());
            V.write_guard().push(2);
            assert_eq!(*V.read_guard(), [1, 2]);
            assert_eq!(V.set(vec![9]), [1, 2]);
            assert_eq!(*V.read_guard(), [9]);
            assert_eq!(CALLS.load(Ordering::Relaxed), 1);

        }

        #[test]
        fn a_failed_build_errors_then_retries() {

            static TRIES: AtomicUsize = AtomicUsize::new(0);
            static V: LazyMut<usize> = LazyMut::new(|| {

                let n = TRIES.fetch_add(1, Ordering::Relaxed);

                if n == 0 {return Err!("first build fails");}

                return Ok(n);

            });

            assert!(V.try_read_guard().is_err());
            assert!(!V.is_init());
            assert_eq!(*V.try_write_guard().unwrap(), 1);

        }

        #[test]
        #[should_panic(expected = "LazyMut failed to initialise")]
        fn read_guard_panics_on_a_failed_build() {

            static V: LazyMut<u8> = LazyMut::new(|| Err!("nope"));

            drop(V.read_guard());

        }

        #[test]
        fn map_and_map_mut_narrow_the_guard() {

            static V: LazyMut<(String, u32)> = LazyMut::new(|| Ok(("a".into(), 1)));

            *V.map_mut(|v| Ok(&mut v.1)).unwrap() += 1;
            assert_eq!(*V.map(|v| Ok(&v.0)).unwrap(), "a");
            assert_eq!(V.read_guard().1, 2);
            assert!(V.map::<u32>(|_| Err!("no field")).is_err());

        }

        #[test]
        fn empty_uses_default() {

            static V: LazyMut<Vec<u8>> = LazyMut::empty();

            assert!(V.read_guard().is_empty());

        }

        #[test]
        fn static_drop_can_only_be_set_once() {

            static V: LazyMut<u8> = LazyMut::empty();

            assert!(V.set_static_drop(|_| Ok(())).is_ok());
            assert!(V.set_static_drop(|_| Ok(())).is_err());

        }

    }

}

pub mod lazy_append {

    use super::*;

    /// A `LazyAppendVec` held for change: what was added or dropped since the file was last written is appended when it drops.
    pub type AppendGuard<'a,K,V> = SaveGuard<'a,RwLockWriteGuard<'a,AppendVec<K,V>>>;
    /// A `LazyAppendMap` held for change, as the map itself: its difference from what the file holds is appended when it drops.
    pub type DiffGuard<'a,K,V> = SaveGuard<'a,RwLockWriteGuard<'a,AppendMap<K,V>>>;

    mod lazy_append_vec {

        use super::*;

        impl<K: Json + PartialOrd,V: Json> LazyAppendVec<K,V> {

            /// Nothing is read until first use.
            pub const fn new(path: impl [const] Into<Init>) -> Self {return Self {state: OnceLock::new(), src: LazyFile::new(path, AppendVec::read, AppendVec::write)};}

            pub const fn file(&self) -> &LazyFile<AppendVec<K,V>> {return &self.src;}

            /// The entries, oldest first: asked of memory, never of the file.
            pub fn get(&self) -> Attempt<RwLockReadGuard<'_,AppendVec<K,V>>> {return Ok(self.lock()?.read_guard());}

            pub fn append_guard(&self) -> Attempt<AppendGuard<'_,K,V>> {

                let guard = self.lock()?.write_guard();

                return Ok(SaveGuard::custom(self.src.path()?, AppendVec::changes, |on_drop| {

                    let convert = (on_drop.convert)(on_drop.inner)?;

                    if convert.is_empty() == false {on_drop.path.as_io().append_line(convert)?;}

                    on_drop.inner.checkpoint();

                    return Ok(());

                }, WriteGuard::map(guard, |whole| whole), MrSealy));

            }

            /// Adds one entry; a failed write is only printed and the entry goes out with the next guard, so a caller that must know uses `append_guard()?.with_error(&slot)`.
            pub fn push(&self, key: K, value: V) -> Attempt<()> {self.append_guard()?.push(key, value); return Ok(());}

            /// Writes the file again as the entries that stand, atomically, and gives how many.
            pub fn consolidate(&self) -> Attempt<usize> {

                let mut state = self.lock()?.write_guard();

                self.src.write(&state)?;

                state.checkpoint();

                return Ok(state.len());

            }

            fn lock(&self) -> Attempt<&RwLock<AppendVec<K,V>>> {

                return Ok(self.state.get_or_try_init::<_,Fail>(|| 
                    
                    Result::Ok(RwLock::new(self.src.read_or_default()?)))?
                
                );

            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            fn file(name: &str) -> PathBuf {

                let path = std::env::temp_dir().join(format!("handrolled_lazy_append_{name}_{}.log", std::process::id()));

                let _ = std::fs::remove_file(&path);

                return path;

            }

            fn count(path: &Path) -> usize {return std::fs::read_to_string(path).unwrap().lines().count();}

            fn values(log: &LazyAppendVec<u64, String>) -> Vec<String> {return log.get().unwrap().iter().map(|(_, value)| value.clone()).collect();}

            #[test]
            fn a_log_appends_only_what_a_guard_added() {

                let path = file("log");
                let log: LazyAppendVec<u64, String> = LazyAppendVec::new(path.clone());

                log.push(1, "one".into()).unwrap();

                {

                    let mut guard = log.append_guard().unwrap();

                    guard.push(2, "two\tand a tab".into());
                    guard.push(3, "three".into());

                    assert_eq!(count(&path), 1, "nothing is written while the guard is held");

                }

                assert_eq!(count(&path), 3);
                assert_eq!(values(&log), ["one", "two\tand a tab", "three"]);
                // read again from the file alone
                assert_eq!(values(&LazyAppendVec::new(path.clone())), values(&log));

                std::fs::remove_file(path).unwrap();

            }

            #[test]
            fn a_drop_is_one_line_and_consolidate_clears_it_out() {

                let path = file("drop");
                let log: LazyAppendVec<u64, String> = LazyAppendVec::new(path.clone());

                for key in 1..=4 {log.push(key, format!("entry {key}")).unwrap();}

                {

                    let mut guard = log.append_guard().unwrap();

                    guard.push(5, "entry 5".into());
                    guard.drop_below(2);
                    guard.drop_below(3);
                    guard.push(6, "entry 6".into());

                }

                assert_eq!(values(&log), ["entry 3", "entry 4", "entry 5", "entry 6"]);
                assert_eq!(count(&path), 7, "four entries, one drop, two more");

                let again: LazyAppendVec<u64, String> = LazyAppendVec::new(path.clone());

                assert_eq!(values(&again), values(&log));
                assert_eq!(count(&path), 7, "reading leaves the file as it is");
                assert_eq!((again.consolidate().unwrap(), count(&path)), (4, 4));

                again.push(7, "entry 7".into()).unwrap();

                assert_eq!(count(&path), 5);

                std::fs::remove_file(path).unwrap();

            }

            #[test]
            fn a_guard_that_adds_and_drops_its_own_entry_writes_nothing() {

                let path = file("own");
                let log: LazyAppendVec<u64, String> = LazyAppendVec::new(path.clone());

                log.push(5, "kept".into()).unwrap();

                {

                    let mut guard = log.append_guard().unwrap();

                    guard.push(1, "gone at once".into());
                    guard.drop_below(3);

                }

                log.append_guard().unwrap().drop_below(2);

                assert_eq!(count(&path), 1, "nor does a drop that drops nothing");
                assert_eq!(values(&log), ["kept"]);
                assert_eq!(values(&LazyAppendVec::new(path.clone())), ["kept"]);

                std::fs::remove_file(path).unwrap();

            }

            #[test]
            fn an_entry_after_a_cut_line_is_kept() {

                use std::io::Write;

                let path = file("cut");
                let log: LazyAppendVec<u64,String> = LazyAppendVec::new(path.clone());

                log.push(1, "first".into()).unwrap();

                // a line cut short while the log is in use: no newline ends it
                std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"+2\t\"cut sho").unwrap();

                log.push(3, "third".into()).unwrap();

                assert_eq!(values(&LazyAppendVec::new(path.clone())), ["first", "third"]);

                std::fs::remove_file(path).unwrap();

            }

            #[test]
            fn what_a_guard_did_not_write_goes_out_with_the_next() {

                let path = file("pending");
                let log: LazyAppendVec<u64,String> = LazyAppendVec::new(path.clone());

                log.push(1, "one".into()).unwrap();
                log.append_guard().unwrap().as_inert().push(2, "held back".into());

                assert_eq!(count(&path), 1);

                log.push(3, "three".into()).unwrap();

                assert_eq!(values(&LazyAppendVec::new(path.clone())), ["one", "held back", "three"]);

                std::fs::remove_file(path).unwrap();

            }

            #[test]
            fn consolidate_counts_what_was_pending_as_written() {

                let path = file("consolidate_pending");
                let log: LazyAppendVec<u64,String> = LazyAppendVec::new(path.clone());

                log.push(1, "one".into()).unwrap();
                log.append_guard().unwrap().as_inert().push(2, "held back".into());
                log.consolidate().unwrap();
                log.push(3, "three".into()).unwrap();

                assert_eq!(values(&LazyAppendVec::new(path.clone())), ["one", "held back", "three"]);

                std::fs::remove_file(path).unwrap();

            }

            #[test]
            fn a_failed_append_reaches_a_slot_of_the_callers() {

                fn add(log: &LazyAppendVec<u64,String>, key: u64, value: &str) -> Attempt<()> {

                    let slot = OnceLock::new();

                    log.append_guard()?.with_error(&slot).push(key, value.into());

                    return match slot.into_inner() {Some(fail) => Err(fail), None => Ok(())};

                }

                let path = file("with_error");
                let log: LazyAppendVec<u64,String> = LazyAppendVec::new(path.clone());

                assert!(add(&log, 1, "one").is_ok());

                // a folder where the file was: it cannot be appended to
                std::fs::remove_file(&path).unwrap();
                std::fs::create_dir(&path).unwrap();

                assert!(add(&log, 2, "two").is_err());

                std::fs::remove_dir(&path).unwrap();

                assert!(add(&log, 3, "three").is_ok());
                assert_eq!(values(&LazyAppendVec::new(path.clone())), ["two", "three"], "what failed went out with the next");

                std::fs::remove_file(path).unwrap();

            }

            #[test]
            fn as_a_static() {

                fn path() -> Attempt<PathBuf> {return Ok(file("static"));}

                static LOG: LazyAppendVec<u64, String> = LazyAppendVec::new(path as PathFn);

                LOG.push(1, "one".into()).unwrap();

                assert_eq!(LOG.get().unwrap().len(), 1);

                std::fs::remove_file(LOG.file().path().unwrap()).unwrap();

            }

        }

    }

    mod lazy_append_map {

        use super::*;

        impl<K: Json + Hashable + Clone,V: Json + PartialEq + Clone> LazyAppendMap<K,V> {

            /// Nothing is read until first use.
            pub const fn new(path: impl [const] Into<Init>) -> Self {return Self {state: OnceLock::new(), src: LazyFile::new(path, AppendMap::read, AppendMap::write)};}

            pub const fn file(&self) -> &LazyFile<AppendMap<K,V>> {return &self.src;}

            /// The map: asked of memory, never of the file.
            pub fn get(&self) -> Attempt<RwLockReadGuard<'_,AppendMap<K,V>>> {return Ok(self.lock()?.read_guard());}

            pub fn diff_guard(&self) -> Attempt<DiffGuard<'_,K,V>> {

                let guard = self.lock()?.write_guard();

                return Ok(SaveGuard::custom(self.src.path()?, AppendMap::changes, |on_drop| {

                    let convert = (on_drop.convert)(on_drop.inner)?;

                    if convert.is_empty() == false {on_drop.path.as_io().append_line(convert)?;}

                    on_drop.inner.checkpoint();

                    return Ok(());

                }, WriteGuard::map(guard, |whole| whole), MrSealy));

            }

            /// Writes the file again as the map that stands, atomically, and gives how many keys it has.
            pub fn consolidate(&self) -> Attempt<usize> {

                let mut state = self.lock()?.write_guard();

                self.src.write(&state)?;

                state.checkpoint();

                return Ok(state.len());

            }

            fn lock(&self) -> Attempt<&RwLock<AppendMap<K,V>>> {

                return Ok(self.state.get_or_try_init::<_,Fail>(|| Result::Ok(RwLock::new(self.src.read_or_default()?)))?);

            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            fn file(name: &str) -> PathBuf {

                let path = std::env::temp_dir().join(format!("handrolled_lazy_append_{name}_{}.log", std::process::id()));

                let _ = std::fs::remove_file(&path);

                return path;

            }

            fn count(path: &Path) -> usize {return std::fs::read_to_string(path).unwrap().lines().count();}

            #[test]
            fn a_map_appends_the_difference_a_guard_made() {

                let path = file("map");
                let map: LazyAppendMap<String, u32> = LazyAppendMap::new(path.clone());

                {

                    let mut guard = map.diff_guard().unwrap();

                    guard.insert("a".into(), 1);
                    guard.insert("b".into(), 2);
                    guard.insert("c".into(), 3);

                }

                assert_eq!(count(&path), 3);

                {

                    let mut guard = map.diff_guard().unwrap();

                    guard.remove("a");
                    *guard.get_mut("b").unwrap() = 20;
                    guard.insert("c".into(), 3);

                }

                assert_eq!(count(&path), 5, "one removed, one changed, one set to what it was");
                drop(map.diff_guard().unwrap());
                assert_eq!(count(&path), 5, "a guard that changed nothing writes nothing");

                let again: LazyAppendMap<String, u32> = LazyAppendMap::new(path.clone());

                assert_eq!(**again.get().unwrap(), HashMap::from([("b".to_string(), 20), ("c".to_string(), 3)]));
                assert_eq!(count(&path), 5, "reading leaves the file as it is");
                assert_eq!((map.consolidate().unwrap(), count(&path)), (2, 2));

                std::fs::remove_file(path).unwrap();

            }

        }

    }

}
