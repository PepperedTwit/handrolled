//! A personal toolkit of handrolled Rust building blocks.
//!
//! Nightly only: it relies on unstable features such as `const_trait_impl` and `try_trait_v2`.
//!
//! - `Attempt` and `Fail`, with `Err!`, `Fail!` and `Panic!`: errors that record where they were raised and passed on.
//! - `math`: unit-typed numbers and simple geometry.
//! - `lazy`: lazily initialised statics, most of them backed by a file.
//! - `locks`: a mutex bonded to a condition variable, and guards that map or save.
//! - `collections`: a list and a map that give what changed since a checkpoint as lines of text.
//! - `helper`: small standalone types such as `TimeInterval`, `LockFile`, `TakeOnce` and `ConstFind`.
//! - `brw`: scratch collections of references that keep their capacity between uses.
//! - `walk`: reaching a node of a tree of mixed types by a path of keys.
//! - `functions`: free `const fn` helpers.
//! - `StrPath` and its typed forms (`FilePath`, `DirPath`, ...): paths as strings, checked for what they point at.
//! - `Args` and `menu`: command-line arguments and a terminal menu.
//! - `Log!`, `Concat!`, `ConstIter!` and `ListedEnum!`: logging, and arrays, loops and enums usable in `const`.
//!
//! Errors are the centre of it: a function returns `Attempt<T>`, `Err!` makes a `Fail` where the problem is, and each `?` it passes
//! through adds its own place, so a printed `Fail` reads as the route the error took.
//!
//! ```
//! use handrolled::*;
//!
//! fn parse(text: &str) -> Attempt<u32> {
//!     if text.is_empty() {return Err!("nothing to parse");}
//!     return Ok(text.parse::<u32>()?); // a std error becomes a `Fail` at the `?`
//! }
//!
//! fn double(text: &str) -> Attempt<u32> {return Ok(parse(text)? * 2);}
//!
//! assert_eq!(double("21").ok(), Some(42));
//! assert!(double("").is_err());
//! assert!(double("x").is_err());
//! ```

#![feature(
    
    try_trait_v2,
    try_trait_v2_residual,
    once_cell_try,
    once_cell_get_mut,
    const_destruct,
    const_trait_impl,
    const_convert,
    const_cmp,
    unsize,
    associated_type_defaults,

)]

pub mod math;
pub mod lazy;
pub mod locks;
pub mod collections;
mod fallible;

pub use traits::*;
pub use static_str::*;
pub use fallible::*;
pub use helper::*;
pub use pathing::*;
pub use args::*;
pub use array::*;
pub use menu::*;
// Macro namespace only: `Err!` and `Panic!` call `$crate::Fail!`, and `SrcCrate!` expands to the hidden `Src!` in a depending crate.
#[doc(inline)]
pub use handrolled_macros::Fail;
#[doc(hidden)]
pub use handrolled_macros::Src;

use locks::*;
use functions::*;
use std::marker::Destruct;
use std::panic::Location;
use std::collections::*;
use std::sync::*;
use std::path::Path;
use serde::*;

/// An `Attempt::Err` holding a `Fail` made by `Fail!` from the same arguments; `Attempt` and `Fail` must be in scope (`use handrolled::*`).
#[macro_export]
macro_rules! Err {
    
    ($($Arg:tt)*) => {
        
        Attempt::Err($crate::Fail!($($Arg)*))
    
    };

}

/// Panics with a `Fail` made by `Fail!` from the same arguments.
#[macro_export]
macro_rules! Panic {
    
    ($($Arg:tt)*) => {$crate::Fail!($($Arg)*).panic()};

}

/// Call once at the head of `main` in a depending crate (`handrolled::SrcCrate!();`), so that a `Fail` can name the functions of that crate's `src/`.
#[macro_export]
macro_rules! SrcCrate {

    () => {{let _ = $crate::Src::add($crate::Src!()).eprint();}};

}

/// Takes what `println!` takes: prints the line, then appends it to `handrolled::LOGGER`.
/// A failed write is reported on stderr rather than panicking.
#[macro_export]
macro_rules! Log {

    ($($Arg:tt)*) => {{

        let msg = format!($($Arg)*);

        println!("{msg}");

        if let Err(fail) = $crate::LOGGER.log(&msg) {eprintln!("Log failed: {fail}");}

    }};

}

/// Joins two const arrays or slices into one array, usable in a `const`: `const ALL: &[&str] = &Concat!(&str, A, &["x", "y"]);`.
#[macro_export]
macro_rules! Concat {

    ($Type:ty, $a:expr, $b:expr) => {{

        const A_LEN: usize = $a.len();
        const B_LEN: usize = $b.len();
        const LEN: usize = A_LEN + B_LEN;

        let mut arr: std::mem::MaybeUninit<[$Type; LEN]> = std::mem::MaybeUninit::uninit();
        let ptr = arr.as_mut_ptr() as *mut $Type;

        let mut i = 0;

        // `write`, not `*p = x`: assignment would drop the uninitialised value already in the slot.
        while i < A_LEN {unsafe {ptr.add(i).write($a[i]);} i += 1;}

        while i < LEN {unsafe {ptr.add(i).write($b[i - A_LEN]);} i += 1;}

        unsafe {arr.assume_init()}

    }};

}

/// A `for` loop that works in `const fn`.
///
/// Over a set: `ConstIter!(set, |val| ...)`, `|i, val|` for the index, `|mut val|` for `&mut` access (a `set: &mut [T]` parameter is passed as `*set`).
/// Over a range: `ConstIter!(a..b, |i| ...)` or `ConstIter!(a..=b, |i| ...)`.
/// `continue` and `break` behave as in a `for` loop (tests in `const_iter_tests`).
///
/// A set is anything with `len()` and `as_ptr()` (`as_mut_ptr()` for the `mut` forms); the macro reads `ptr.add(i)` unchecked for `i < len()`, so those two methods must agree.
///
/// `a..=b` runs to `b + 1`, so `b` must not be the type's maximum, and the first argument is scanned one token per macro step, so it must stay under the recursion limit (128 by default).
#[macro_export]
macro_rules! ConstIter {

    // Entry is the catch-all arm at the bottom. It hands every call to `@Scan`, which walks the tokens
    // before the first top-level comma one at a time looking for `..` or `..=`. (`$lo:expr ..` cannot be
    // matched directly: nothing but `=>`, `,` or `;` may follow an `expr` fragment.) A `..` inside
    // brackets or parentheses is part of one token group, so `data[1..3]` is still a set.
    (@Scan [$($lo:tt)+] [$($all:tt)*] .. $hi:expr, |$i:pat_param| $body:expr) => {$crate::ConstIter!(@Range $($lo)+, $hi, |$i| $body);};

    (@Scan [$($lo:tt)+] [$($all:tt)*] ..= $hi:expr, |$i:pat_param| $body:expr) => {$crate::ConstIter!(@Range $($lo)+, $hi + 1, |$i| $body);};

    // Reached the comma without finding a range: it is a set.
    (@Scan [$($lo:tt)*] [$($all:tt)*] , $($rest:tt)*) => {$crate::ConstIter!(@Set $($all)*);};

    // Move one token along and look again.
    (@Scan [$($lo:tt)*] [$($all:tt)*] $next:tt $($rest:tt)*) => {$crate::ConstIter!(@Scan [$($lo)* $next] [$($all)*] $($rest)*);};

    (@Range $lo:expr, $hi:expr, |$i:pat_param| $body:expr) => {{

        let (mut __i, __end) = ($lo, $hi);

        while __i < __end {

            let $i = __i;

            // Before the body, so a `continue` in it still moves on.
            __i += 1;

            $body;

        }

    }};

    // The `mut` arms come first: `mut val` is itself a pattern, so the plain arms would take it as a by-value binding.
    (@Set $set:expr, |$i:pat_param, mut $val:pat_param| $body:expr) => {$crate::ConstIter!(@Loop as_mut_ptr, mut, $set, |$i, $val| $body);};

    (@Set $set:expr, |mut $val:pat_param| $body:expr) => {$crate::ConstIter!(@Loop as_mut_ptr, mut, $set, |_, $val| $body);};

    (@Set $set:expr, |$i:pat_param, $val:pat_param| $body:expr) => {$crate::ConstIter!(@Loop as_ptr,, $set, |$i, $val| $body);};

    (@Set $set:expr, |$val:pat_param| $body:expr) => {$crate::ConstIter!(@Loop as_ptr,, $set, |_, $val| $body);};

    (@Loop $Fn:ident, $($Mut:ident)?, $set:expr, |$i:pat_param, $val:pat_param| $body:expr) => {{

        // Borrowed, not taken by value: an owned array is edited in place rather than copied, and `$set` is evaluated once.
        let __set = &$($Mut)? $set;

        match __set.len() {

            0 => {},
            
            __len => { // At least one element

                let (mut __i, __ptr) = (0, __set.$Fn());

                while __i < __len {

                    let __val = unsafe {&$($Mut)?*__ptr.add(__i)};
                    let ($i, $val) = (__i, __val);

                    // Before the body, so a `continue` in it still moves on.
                    __i += 1;

                    $body;

                }

            }

        }

        // Keeps the borrow alive for the whole loop, so the body cannot touch `$set` itself
        // (a `push` there could reallocate and leave `__ptr` dangling).
        let _ = &__set;

    }};

    ($($all:tt)*) => {$crate::ConstIter!(@Scan [] [$($all)*] $($all)*);};

}

/// An enum that knows its variants: how many, each one in order, and each one's name.
#[macro_export]
macro_rules! ListedEnum {

    ($Name:ident {$($Variant:ident),*}) => {

        #[derive(Clone, Copy)]
        #[repr(u8)]
        pub enum $Name {$($Variant),*}

        impl $Name {

            pub const LEN: usize = [$(stringify!($Variant)),*].len();

            pub const NAMES: [&'static str; Self::LEN] = [$(stringify!($Variant)),*];

            pub const ALL: [$Name; Self::LEN] = [$($Name::$Variant),*];

            pub const fn as_usize(&self) -> usize {return *self as u8 as usize;}

            pub const fn name(&self) -> &'static str {return Self::NAMES[self.as_usize()];}

            /// The variant of exactly this name.
            pub const fn find(name: &str) -> Option<Self> {

                return match $crate::helper::ConstFind::new(name).among(&Self::NAMES) {
                    
                    Some(at) => Some(Self::ALL[at]),
                    None => None
                
                };

            }

            /// The variant `text` is, as loosely as its filters say: `Self::find_as(ConstFind::new("north west").lowercase().no_space())` is `NorthWest`.
            pub const fn find_as(text: $crate::helper::ConstFind) -> Option<Self> {

                return match text.among(&Self::NAMES) {
                    
                    Some(at) => Some(Self::ALL[at]),
                    None => None
                    
                };

            }

        }

    };
}

mod traits {

    pub(crate) use sealed::MrSealy;
    pub use locks::{ReadGuard, WriteGuard};

    use super::*;
    
    /// Video checks that shell out to `ffmpeg` and `ffprobe`, which must be on `PATH`.
    pub trait ExtVideoPath: AsRef<StrPath> {

        fn get(&self) -> &StrPath;

        /// Not implemented: calling it panics.
        fn is_corrupted(&self) -> Attempt<bool> {unimplemented!()}

        /// Not implemented: calling it panics.
        fn is_truncated(&self) -> Attempt<bool> {unimplemented!()}

        fn validate(&self) -> Attempt<String> {

            let output = std::process::Command::new("ffmpeg")
                .arg("-v").arg("error")
                .arg("-i").arg(self.get())
                .arg("-f").arg("null")
                .arg("-")
                .output()?;

            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

            if !output.status.success() {return Err!("ffmpeg validation failed for {:?}: {}", self.get(), stderr);}

            return Ok(stderr);

        }

        fn get_duration(&self) -> Attempt<f64> {

            let this = self.get();

            let output = std::process::Command::new("ffprobe")
                .args(&[
                    "-v", "error",
                    "-show_entries", "format=duration",
                    "-of", "default=noprint_wrappers=1:nokey=1"
                ])
                .arg(this)
                .output()?;

            if !output.status.success() {return Err!("ffprobe failed for {:?}", this);}

            return Ok(String::from_utf8(output.stdout)?.trim().parse::<f64>()?);

        }

    }
    pub trait ToolTrait: Sized {

        const FLAG: &'static str;
        const DESC: &'static str;

        fn parse(args: &Args) -> Attempt<Option<Self>>;
        
        fn execute(self) -> Attempt<()>;

        fn required_args() -> String;

        fn optional_args() -> String {return String::new();}

        fn help() -> String {

            use std::fmt::Write;

            let mut output = String::new();
            let required = Self::required_args();
            let optional = Self::optional_args();

            writeln!(output, "  {}", Self::FLAG).unwrap();
            writeln!(output, "      {}", Self::DESC).unwrap();
            
            if !required.is_empty() {

                writeln!(output, "      Required: {required}").unwrap();

            }
            
            if !optional.is_empty() {

                writeln!(output, "      Optional: {optional}").unwrap();

            }
            
            writeln!(output).unwrap();

            return output;

        }

    }
    pub trait Function: ToolTrait {const NAME: &'static str;}
    pub trait ExtIterator: Iterator + Sized {

        fn join(mut self, sep: impl AsRef<str>) -> String where Self::Item: std::fmt::Display {

            use std::fmt::Write;

            let sep: &str = sep.as_ref();
            let mut string = match self.next() {

                Some(x) => x.to_string(),
                None => return String::new(),

            };

            for x in self {write!(string, "{}{}", sep, x).unwrap();} 

            return string;

        }

    }
    pub trait ExtStr: AsRef<str> {

        fn is_numeric(&self) -> bool {

            let this = self.as_ref();

            if this.is_empty() {return false;}

            let start = if this.starts_with('-') || this.starts_with('+') {1} else {0};

            return this[start..].chars().all(|c| c.is_ascii_digit());

        }

        fn trim_all(&self) -> String {
            
            return self.as_ref().split_whitespace().join(" ");

        }

        fn unindent(&self) -> String {

            let src: &str = self.as_ref();

            let len = src.lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| 
                
                    line.char_indices()
                        .take_while(|(_, c)| c.is_whitespace())
                        .count()
                
                ).min()
                .unwrap_or(0);

            return src.lines()
                .map(|line| line.get(len..).unwrap_or(line))
                .collect::<Vec<&str>>()
                .join("\n");

        }

    }
    pub trait ExtPath: AsRef<std::path::Path> {

        fn as_io(&self) -> IO<'_> {return IO::new(self.as_ref(), MrSealy);}

        /// `<path>.bck`: the name a backup copy of this file is kept under.
        fn as_bck(&self) -> std::ffi::OsString {

            let mut backup = self.as_ref().as_os_str().to_owned();

            backup.push(".bck");

            return backup;

        }

    }
    pub trait ExtResult<T,E> {

        fn as_attempt(self) -> Attempt<T>;
        
        fn eprint(self) -> Option<T>;
    
    }
    pub trait EPrintPipe {

        fn eprint_pipe(self) -> Self;

    }
    pub trait AttemptFrom<T>: Sized {fn attempt_from(input: T) -> Attempt<Self>;}
    pub trait AttemptInto<T>: Sized {fn attempt_into(self) -> Attempt<T>;}
    pub trait Json: Serialize + for<'a> Deserialize<'a> {}
    /// One interface over `RefCell`, `Mutex` and `RwLock`.
    pub trait Lock: Sized {

        type Item;
        type WG<'a>: WriteGuard<'a,Target = Self::Item, SaveGuard = Self::SG<'a>> where Self: 'a;
        type SG<'a>: std::ops::DerefMut<Target = Self::Item> where Self: 'a;

        fn new(item: Self::Item) -> Self;

        fn write_guard(&self) -> Self::WG<'_>;

        fn save_guard<'a>(&'a self, path: &'a std::path::Path, convert: lazy::Write<Self::Item>) -> Self::SG<'a> {

            return self.write_guard().as_save_guard(path, convert);

        }

    }
    pub trait ReadLock: Lock {
        
        type RG<'a>: ReadGuard<'a,Target = Self::Item> where Self: 'a;

        fn read_guard(&self) -> Self::RG<'_>;

    }
    pub trait Hashable: std::hash::Hash + Eq {
        
        fn hash_key(&self) -> u64 {return self.hash_key_with(std::hash::DefaultHasher::new());}

        fn hash_key_with<H: std::hash::Hasher>(&self, mut state: H) -> u64 {self.hash(&mut state); return state.finish();}

    }
    pub trait HasKey<K: Clone> {

        fn key(&self) -> &K;

        fn grab_key(&self) -> K {

            return self.key().clone();

        }
    
    }

    mod sealed {pub struct MrSealy;}

    mod implementations {

        use super::*;

        impl<T: Serialize + for<'a> Deserialize<'a>> Json for T {}

        impl<I> ExtIterator for I where I: Iterator {}

        impl<T> Lock for std::cell::RefCell<T> {

            type Item = T;
            
            type WG<'a> = std::cell::RefMut<'a,T> where Self: 'a;
            type SG<'a> = <Self::WG<'a> as WriteGuard<'a>>::SaveGuard where Self: 'a;

            fn new(item: Self::Item) -> Self {return std::cell::RefCell::new(item);}

            fn write_guard(&self) -> Self::WG<'_> {return self.borrow_mut();}

        }

        impl<T> ReadLock for std::cell::RefCell<T> {

            type RG<'a> = std::cell::Ref<'a,T> where Self: 'a;

            fn read_guard(&self) -> Self::RG<'_> {return self.borrow();}

        }

        impl<T> Lock for std::sync::RwLock<T> {
            
            type Item = T;
            type WG<'a> = std::sync::RwLockWriteGuard<'a,T> where Self: 'a;
            type SG<'a> = <Self::WG<'a> as WriteGuard<'a>>::SaveGuard where Self: 'a;

            fn new(item: Self::Item) -> Self {return std::sync::RwLock::new(item);}

            fn write_guard(&self) -> Self::WG<'_> {return self.write().unwrap();}

        }

        impl<T> ReadLock for std::sync::RwLock<T> {

            type RG<'a> = std::sync::RwLockReadGuard<'a,T> where Self: 'a;

            fn read_guard(&self) -> Self::RG<'_> {return self.read().unwrap();}

        }

        impl<T> Lock for std::sync::Mutex<T> {
            
            type Item = T;
            type WG<'a> = std::sync::MutexGuard<'a,T> where Self: 'a;
            type SG<'a> = <Self::WG<'a> as WriteGuard<'a>>::SaveGuard where Self: 'a;

            fn new(item: Self::Item) -> Self {return std::sync::Mutex::new(item);}

            fn write_guard(&self) -> Self::WG<'_> {return self.lock().unwrap();}

        }

        impl<T> ExtVideoPath for T where T: AsRef<StrPath> {

            fn get(&self) -> &StrPath {return self.as_ref();}

        }

        impl<S: AsRef<str>> ExtStr for S {}
        impl<T: AsRef<std::path::Path>> ExtPath for T {}

        impl<T,E> ExtResult<T,E> for Result<T,E> where E: std::fmt::Debug {

            #[track_caller]
            fn as_attempt(self) -> Attempt<T> {

                return Attempt::from(self, Location::caller());

            }

            #[track_caller]
            fn eprint(self) -> Option<T> {

                return Attempt::from(self, Location::caller()).eprint();

            }

        }

        impl<T: std::hash::Hash + Eq + ?Sized> Hashable for T {}

    }

}

/// Free helper functions.
pub mod functions {

    pub const fn const_str_eq(a: &str, b: &str) -> bool {

        let (a, b) = (a.as_bytes(), b.as_bytes());

        if a.len() != b.len() {return false;}

        ConstIter!(a, |at, byte| {

            if *byte != b[at] {return false;}

        });

        return true;

    }

}

/// Small standalone types: `TimeInterval`, `LockFile`, `TakeOnce`, `ConstFind`, `TempGuard`, and the process-wide `LOGGER`.
pub mod helper {

    pub use logger::LOGGER;

    use super::*;
    use std::time::*;
    use std::fs::{*, TryLockError};

    /// A stretch of time held as three linked values (start, finish and duration), any two giving the third; each is filled in once through `&self`, so it can be a `static`.
    /// Use it as a stopwatch (`start` ... `finish`), or as a deadline by giving it a duration or a finish ahead of time; the `set_*` methods and `reset` replace values and need `&mut self`.
    #[derive(Clone, Debug)]
    pub struct TimeInterval {start: OnceLock<Instant>, finish: OnceLock<Instant>, duration: OnceLock<Duration>}
    
    /// A single-instance guard, not a reusable lock: `acquire` once at the head of `main` and hold the result until exit; another process still holding it after `wait` is a panic.
    pub struct LockFile {path: &'static str, file: Mutex<Option<File>>}
    /// Serialises a borrowed collection as a sequence, through a function that gives an iterator over it.
    pub struct IterSerializable<'a,T,I: Iterator> {map: &'a T,  as_iter: fn(&'a T) -> I}
    /// A path whose file is removed when the guard is dropped.
    pub enum TempGuard<'a> {Owned(std::path::PathBuf), Borrowed(&'a std::path::Path)}
    /// A value that can be moved out through `&self`, by the first caller only. Lock-free.
    ///
    /// There is deliberately no `&self` way to look at the value: a reference handed out that way could still be alive when another thread `take`s the value out from under it. Looking inside needs exclusive access (`get_mut`, `into_inner`); through `&self` there is only `is_taken`.
    pub struct TakeOnce<T> {value: std::cell::UnsafeCell<Option<T>>, taken: atomic::AtomicBool}

    /// A text to look in, and how loosely: each filter chained on it is applied to both sides of whatever comparison ends the chain. All of it works in a `const fn`, a byte at a time and without a copy; lowercase and the word test know ASCII letters only.
    #[derive(Clone, Copy)]
    pub struct ConstFind<'a> {

        str: &'a str,
        lowercase: bool,
        no_space: bool,
        no_punctuation: bool,

    }

    /// A path with the file operations on it, got from any path with `as_io()`, so that `save` and `append` are not names on every string and path.
    #[repr(transparent)]
    pub struct IO<'a> {path: &'a std::path::Path}

    mod io {

        use super::*;
        use std::io::*;
        use std::sync::atomic::*;

        impl<'a> IO<'a> {

            pub const fn new(path: &'a std::path::Path, _: MrSealy) -> Self {return IO {path};}

            pub fn build_from_json<T: de::DeserializeOwned>(&self) -> Attempt<T> {

                return Ok(serde_json::from_str(&std::fs::read_to_string(self)?)?);

            }

            /// Replaces the file by writing a temporary sibling and renaming it over the target (atomic on POSIX within one directory), rather than appending or truncating in place, so a reader sees the whole old content or the whole new.
            ///
            /// No open file handle may span this call and nothing may lock the target itself: the rename replaces the inode, so a handle held across it writes to the old, unlinked file, and a lock on it guards a file that is never opened again. Lock a sibling that is never renamed, such as `<file>.lock`.
            ///
            /// The directory is synced after the rename as well as the file before it: a rename is directory metadata, which syncing the file does not cover.
            pub fn save(&self, input: impl AsRef<str>) -> Attempt<()> {

                // Appended, not `with_extension`: that would give `a.json` and `a.toml` the same
                // temp. The counter separates concurrent saves within one process (same pid).
                static SEQ: AtomicU64 = AtomicU64::new(0);

                let path = self.as_ref();
                let text = input.as_ref();

                let mut tmp_name = path.as_os_str().to_owned();
                tmp_name.push(format!(".tmp.{}.{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));

                let tmp: TempGuard = std::path::PathBuf::from(tmp_name).into();

                {

                    let mut f = std::fs::File::create(&tmp)?;
                    f.write_all(text.as_bytes())?;
                    f.sync_data()?;

                }

                std::fs::rename(&tmp, path)?;

                if let Some(dir) = path.parent() {

                    // A bare filename's parent is "", which can't be opened.
                    let dir = if dir.as_os_str().is_empty() {std::path::Path::new(".")} else {dir};

                    if let Result::Ok(d) = std::fs::File::open(dir) {let _ = d.sync_all();}

                }

                return Ok(());

            }

            /// Adds to the end of the file, making it if it is not there; the file is opened and closed within the call, so a `save` in between loses nothing, and the write is not synced.
            pub fn append(&self, input: impl AsRef<str>) -> Attempt<()> {

                let mut file = std::fs::OpenOptions::new().create(true).append(true).open(self.as_ref())?;

                file.write_all(input.as_ref().as_bytes())?;

                return Ok(());

            }

            /// As `append`, starting on a new line if the file does not end in one, so text added after a line that was cut short is not joined to it.
            pub fn append_line(&self, input: impl AsRef<str>) -> Attempt<()> {

                let cut = std::fs::File::open(self.path).is_ok_and(|mut file| {

                    let mut last = [b'\n'];

                    return file.seek(SeekFrom::End(-1)).is_ok() && file.read_exact(&mut last).is_ok() && last[0] != b'\n';

                });

                return if cut {self.append(format!("\n{}", input.as_ref()))} else {self.append(input)};

            }

        }

        impl Copy for IO<'_> {}
        impl Clone for IO<'_> {fn clone(&self) -> Self {return *self;}}

        impl std::ops::Deref for IO<'_> {type Target = Path; fn deref(&self) -> &Self::Target {return &self.path;}}

        impl AsRef<Path> for IO<'_> {fn as_ref(&self) -> &Path {return &self.path;}}

        impl std::fmt::Display for IO<'_> {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                write!(f, "{}", self.path.display())

            }

        }

    }

    mod const_find {

        use super::*;

        impl<'a> ConstFind<'a> {

            pub const fn new(str: &'a str) -> Self {

                return Self {

                    str,
                    lowercase: false,
                    no_space: false,
                    no_punctuation: false,

                };

            }

            /// Capitals count as their small letters.
            pub const fn lowercase(mut self) -> Self {self.lowercase = true; return self;}

            /// Spaces, tabs and line ends count for nothing.
            pub const fn no_space(mut self) -> Self {self.no_space = true; return self;}

            /// Punctuation counts for nothing: "a (b)" is "a b".
            pub const fn no_punctuation(mut self) -> Self {self.no_punctuation = true; return self;}

            /// The whole text is `other`.
            pub const fn is(self, other: &str) -> bool {

                return match self.stands(0, other.as_bytes()) {
                    
                    Some(end) => self.next(self.str.as_bytes(), end).is_none(),
                    None => false
                
                };

            }

            pub const fn starts_with(self, start: &str) -> bool {
                
                return self.stands(0, start.as_bytes()).is_some();
            
            }

            pub const fn contains(self, substr: &str) -> bool {

                let mut at = 0;

                while at <= self.str.len() {

                    if self.stands(at, substr.as_bytes()).is_some() {return true;}

                    at += 1;

                }

                return false;

            }

            /// `word` stands in the text as a word or a run of words, not as part of a longer one: "cat" is in "a cat sat" and not in "concatenate".
            pub const fn word(self, word: &str) -> bool {

                let (text, mut at) = (self.str.as_bytes(), 0);

                if self.next(word.as_bytes(), 0).is_none() {return false;}

                while at < text.len() {

                    if self.keeps(text[at]) && (at == 0 || !Self::worded(text[at - 1])) && let Some(end) = self.stands(at, word.as_bytes()) && (end == text.len() || !Self::worded(text[end])) {return true;}

                    at += 1;

                }

                return false;

            }

            /// Which of `names` the whole text is: its place in the list. None when it is none of them.
            pub const fn among(self, names: &[&str]) -> Option<usize> {

                let mut at = 0;

                while at < names.len() {

                    if self.is(names[at]) {return Some(at);}

                    at += 1;

                }

                return None;

            }

            /// Whether the filters let this byte count.
            const fn keeps(&self, byte: u8) -> bool {
                
                return !(self.no_space && byte.is_ascii_whitespace()) && !(self.no_punctuation && byte.is_ascii_punctuation());
            
            }

            /// The first byte that counts at or after `at`, as the filters leave it, and where to look for the next.
            const fn next(&self, text: &[u8], mut at: usize) -> Option<(u8, usize)> {

                while at < text.len() {

                    if self.keeps(text[at]) {
                        
                        return Some((if self.lowercase {text[at].to_ascii_lowercase()} else {text[at]}, at + 1));
                    
                    }

                    at += 1;

                }

                return None;

            }

            /// Where in the text `other` ends when it stands there from `at` on; None when it doesn't.
            const fn stands(&self, at: usize, other: &[u8]) -> Option<usize> {

                let (text, mut here, mut there) = (self.str.as_bytes(), at, 0);

                while let Some((want, after)) = self.next(other, there) {

                    let Some((have, next)) = self.next(text, here) else {return None};

                    if have != want {return None;}

                    (here, there) = (next, after);

                }

                return Some(here);

            }

            /// A byte of a word: a letter, a digit, or part of a letter beyond ASCII.
            const fn worded(byte: u8) -> bool {return byte.is_ascii_alphanumeric() || byte >= 128;}

        }

        const _: () = {

            let text = ConstFind::new("The Quick (brown) Fox");

            assert!(text.is("The Quick (brown) Fox") && !text.is("The Quick") && !text.is("the quick (brown) fox"));
            assert!(text.lowercase().is("the quick (brown) fox") && text.lowercase().no_space().is("TheQuick(brown)Fox") && text.no_punctuation().is("The Quick brown Fox"));
            assert!(text.starts_with("The") && !text.starts_with("Quick") && text.contains("uick (br") && text.contains("") && !text.contains("quick"));

            // a word is never part of a longer one
            assert!(text.word("Quick") && text.word("brown") && text.word("Quick (brown)") && !text.word("row") && !text.word("Qui") && !text.word(""));
            assert!(text.contains("row") && text.lowercase().word("fox") && text.lowercase().no_space().no_punctuation().word("QuickBrown") && !text.lowercase().no_space().word("QuickBrown"));

            assert!(matches!(text.lowercase().among(&["a slow fox", "the quick (brown) fox"]), Some(1)) && text.among(&["Quick", "Fox"]).is_none());

        };

    }

    mod time_interval {

        use super::*;

        const MILLISECOND: u64 = 1;
        const SECOND: u64 = MILLISECOND * 1000;
        const MINUTE: u64 = SECOND * 60;
        const HOUR: u64 = MINUTE * 60;
        const DAY: u64 = HOUR * 24;
        const WEEK: u64 = DAY * 7;
        const FORTNIGHT: u64 = WEEK * 2;
        const MONTH: u64 = YEAR / 12;
        const YEAR: u64 = DAY * 365;
        const DECADE: u64 = YEAR * 10;
        const CENTURY: u64 = YEAR * 100;

        impl TimeInterval {

            pub const MILLISECOND: Duration = Duration::from_millis(MILLISECOND);
            pub const SECOND: Duration = Duration::from_millis(SECOND);
            pub const MINUTE: Duration = Duration::from_millis(MINUTE);
            pub const HOUR: Duration = Duration::from_millis(HOUR);
            pub const DAY: Duration = Duration::from_millis(DAY);
            pub const WEEK: Duration = Duration::from_millis(WEEK);
            pub const FORTNIGHT: Duration = Duration::from_millis(FORTNIGHT);
            pub const MONTH: Duration = Duration::from_millis(MONTH);
            pub const YEAR: Duration = Duration::from_millis(YEAR);
            pub const DECADE: Duration = Duration::from_millis(DECADE);
            pub const CENTURY: Duration = Duration::from_millis(CENTURY);

            pub const fn default() -> Self {
                
                return Self {start: OnceLock::new(), finish: OnceLock::new(), duration: OnceLock::new()};
            
            }

            /// A start after the finish is swapped with it, the two ends override a duration given with them, and a duration that puts an end out of `Instant`'s range panics.
            pub fn new(mut start: Option<Instant>, mut finish: Option<Instant>, duration: Option<Duration>) -> Self {

                let mut output = Self::default();

                if let (Some(start), Some(finish)) = (start.as_mut(), finish.as_mut()) {

                    if start > finish {std::mem::swap(start, finish);}

                }

                if let Some(duration) = duration {output.duration.set(duration).unwrap();}

                if let Some(instant) = start {output.set_start(instant).unwrap();}

                if let Some(instant) = finish {output.set_finish(instant).unwrap();}

                return output;
            
            }

            /// Starts it now if it hasn't started; either way, returns when it started.
            pub fn start(&self) -> &Instant {
                
                return self.start.get_or_init(|| 
                
                    match (self.duration.get(), self.finish.get()) {

                        (Some(d), Some(f)) => f.checked_sub(*d).unwrap_or(*f),

                        (Some(d), None) => {

                            let s = Instant::now();
                            let f = s.checked_add(*d).unwrap_or_else(|| s + Self::CENTURY);
                            let _ = self.finish.set(f);

                            s

                        },

                        (None, Some(f)) => {

                            let mut s = Instant::now();

                            if &s > f {s = *f;}

                            let _ = self.duration.set(f.saturating_duration_since(s));

                            s

                        },

                        (None, None) => Instant::now(),
                        
                    }
                
                );
            
            }

            /// Finishes it now if it has no finish yet (starting it first if needed); either way, returns the finish.
            pub fn finish(&self) -> &Instant {
                
                return self.finish.get_or_init(|| 
                
                    match (self.start.get(), self.duration.get()) {

                        (Some(s), Some(d)) => s.checked_add(*d).unwrap_or_else(|| *s + Self::CENTURY),

                        (Some(s), None) => {
                            
                            let f = Instant::now().max(*s);

                            let _ = self.duration.set(f.saturating_duration_since(*s));

                            f

                        },

                        (None, Some(d)) => {

                            let f = Instant::now();

                            let _ = self.start.set(f.checked_sub(*d).unwrap_or(f));

                            f

                        },

                        (None, None) => Instant::now(),
                        
                    }
                
                );
            
            }

            pub fn duration(&self) -> Option<&Duration> {

                if let Some(duration) = self.duration.get() {return Some(duration);}

                let (start, finish) = (self.start.get()?, self.finish.get()?);

                return Some(self.duration.get_or_init(|| finish.saturating_duration_since(*start)));

            }

            pub fn set_start(&mut self, instant: Instant) -> Attempt<Option<Instant>> {

                if let Some(finish) = self.finish.get() {

                    if &instant > finish {

                        return Err!("Start instant cannot be after finish instant.");

                    }

                    self.duration.take();

                    let _ = self.duration.set(finish.saturating_duration_since(instant));
                    
                } else if let Some(duration) = self.duration.get() {

                    let Some(finish) = instant.checked_add(*duration) else {

                        return Err!("Finish instant cannot be represented with the given duration.");

                    };

                    let _ = self.finish.set(finish);

                }

                let output = self.start.take();

                let _ = self.start.set(instant);

                return Ok(output);
            
            }

            pub fn set_finish(&mut self, instant: Instant) -> Attempt<Option<Instant>> {

                if let Some(start) = self.start.get() {

                    if &instant < start {

                        return Err!("Finish instant cannot be before start instant.");

                    }

                    self.duration.take();

                    let _ = self.duration.set(instant.saturating_duration_since(*start));
                    
                } else if let Some(duration) = self.duration.get() {

                    let Some(start) = instant.checked_sub(*duration) else {

                        return Err!("Start instant cannot be represented with the given duration.");

                    };

                    let _ = self.start.set(start);

                }

                let output = self.finish.take();

                let _ = self.finish.set(instant);

                return Ok(output);
            
            }

            pub fn set_duration(&mut self, duration: Duration) -> Attempt<Option<Duration>> {

                match (self.start.get(), self.finish.get()) {

                    (Some(start), _) => {

                        let Some(finish) = start.checked_add(duration) else {

                            return Err!("Finish instant cannot be represented with the given duration.");

                        };

                        self.finish.take();
                        let _ = self.finish.set(finish);

                    },

                    (_, Some(finish)) => {

                        let Some(start) = finish.checked_sub(duration) else {

                            return Err!("Start instant cannot be represented with the given duration.");

                        };

                        self.start.take();
                        let _ = self.start.set(start);

                    },

                    _ => {}

                }

                let output = self.duration.take();

                let _ = self.duration.set(duration);

                return Ok(output);
            
            }

            // Setting the ends (each only takes effect once) --------------------------------------------------------------

            /// Sets the finish to `instant`, no earlier than the start; false if a finish was already set. Starts it if needed.
            pub fn finish_at(&self, instant: Instant) -> bool {return self.finish.set(instant.max(*self.start())).is_ok();}

            /// Sets the finish `duration` after the start, starting it if needed; false if a finish was already set.
            /// A duration too long to represent means "never" (a century on).
            pub fn finish_after(&self, duration: Duration) -> bool {

                let start = *self.start();

                return self.finish_at(start.checked_add(duration).unwrap_or_else(|| start + Self::CENTURY));

            }

            /// Clears all three, ready to be used again. (A duration left behind would fix the finish on the next `start`.)
            pub fn reset(&mut self) -> (Option<Instant>, Option<Instant>, Option<Duration>) {
                
                return (self.start.take(), self.finish.take(), self.duration.take());

            }

            // Reading it --------------------------------------------------------------------------------------------------

            /// When it started, if it has been started (possibly at a time still to come).
            pub fn started(&self) -> Option<&Instant> {return self.start.get();}

            /// Its finish, if one is set: a past one it stopped at, or a future one it is heading for.
            pub fn finished(&self) -> Option<&Instant> {return self.finish.get();}

            pub fn has_started(&self) -> bool {return self.started().is_some_and(|start| Instant::now() >= *start);}

            /// A finish is set and has passed.
            pub fn is_over(&self) -> bool {return self.finished().is_some_and(|finish| Instant::now() >= *finish);}

            /// Started and not over.
            pub fn is_running(&self) -> bool {return self.has_started() && !self.is_over();}

            /// Time from the start to now, or to the finish once that has passed (it stops counting there).
            /// Zero if it hasn't started.
            pub fn elapsed(&self) -> Duration {

                let Some(start) = self.started() else {return Duration::ZERO;};

                let end = self.finished().map_or_else(Instant::now, |finish| (*finish).min(Instant::now()));

                return end.saturating_duration_since(*start);

            }

            /// Time left until the finish, zero once it is over; None if no finish is set.
            /// The value to hand to a `wait_until_for` or a `sleep`.
            pub fn remaining(&self) -> Option<Duration> {

                return Some(self.finished()?.saturating_duration_since(Instant::now()));

            }

            /// Time since the finish passed; zero before that, or if no finish is set.
            pub fn overrun(&self) -> Duration {

                return self.finished().map_or(Duration::ZERO, |finish| Instant::now().saturating_duration_since(*finish));

            }

            /// How far through it is, from 0.0 to 1.0; None if no finish is set. An empty interval is 1.0.
            pub fn progress(&self) -> Option<f64> {

                let duration = self.duration()?;

                if duration.is_zero() {return Some(1.0);}

                return Some((self.elapsed().as_secs_f64() / duration.as_secs_f64()).min(1.0));

            }

            /// Blocks the thread until the finish; returns at once if it is over or no finish is set.
            pub fn sleep_remaining(&self) {if let Some(left) = self.remaining() {std::thread::sleep(left);}}

            // Against other times -----------------------------------------------------------------------------------------

            /// `start <= instant < finish`; with no finish set, any instant from the start on. False if not started.
            pub fn contains(&self, instant: &Instant) -> bool {

                return self.started().is_some_and(|start| start <= instant) && self.finished().is_none_or(|finish| instant < finish);

            }

            /// Whether the two share any time (an unset finish counts as open-ended). Touching end to start is not
            /// overlapping, and an interval that hasn't started overlaps nothing.
            pub fn overlaps(&self, other: &Self) -> bool {

                let (Some(a), Some(b)) = (self.started(), other.started()) else {return false;};

                return other.finished().is_none_or(|finish| a < finish) && self.finished().is_none_or(|finish| b < finish);

            }
            
        }

        impl Default for TimeInterval {fn default() -> Self {return Self::default();}}

        impl From<Instant> for TimeInterval {fn from(instant: Instant) -> Self {return Self::new(Some(instant), None, None);}}

        impl From<Duration> for TimeInterval {fn from(duration: Duration) -> Self {return Self::new(None, None, Some(duration));}}

        impl From<(Instant,Instant)> for TimeInterval {
            
            fn from((start, finish): (Instant,Instant)) -> Self {

                return Self::new(Some(start), Some(finish), None);
            
            }
        
        }

        impl From<[Instant; 2]> for TimeInterval {
            
            fn from([start, finish]: [Instant; 2]) -> Self {

                return Self::new(Some(start), Some(finish), None);
            
            }
        
        }

        impl From<(Instant,Duration)> for TimeInterval {
            
            fn from((start, duration): (Instant,Duration)) -> Self {

                return Self::new(Some(start), None, Some(duration));
            
            }
        
        }

        impl From<(Duration,Instant)> for TimeInterval {
            
            fn from((duration, finish): (Duration,Instant)) -> Self {

                return Self::new(None, Some(finish), Some(duration));
            
            }
        
        }

        /// `not started`, `1.2s` (no finish set), `1.2s of 5s` (heading for a finish), or `5s (over by 300ms)`.
        impl std::fmt::Display for TimeInterval {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                // Whole milliseconds: nobody reads the nanoseconds.
                let round = |duration: Duration| Duration::from_millis(duration.as_millis() as u64);

                if self.started().is_none() {return write!(f, "not started");}

                let Some(duration) = self.duration() else {return write!(f, "{:?}", round(self.elapsed()));};

                if self.is_over() {return write!(f, "{:?} (over by {:?})", round(*duration), round(self.overrun()));}

                return write!(f, "{:?} of {:?}", round(self.elapsed()), round(*duration));

            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            const SEC: Duration = TimeInterval::SECOND;

            /// Fixed instants around now, far enough apart that the test's own running time doesn't matter.
            fn at(seconds: i64) -> Instant {

                let now = Instant::now();

                return if seconds >= 0 {now + SEC * seconds as u32} else {now - SEC * (-seconds) as u32};

            }

            /// Both ends measured from one reading of the clock, so the length is exact.
            fn between(start: i64, finish: i64) -> TimeInterval {

                let begin = at(start);

                return TimeInterval::new(Some(begin), Some(begin + SEC * (finish - start) as u32), None);

            }

            #[test]
            fn any_two_give_the_third() {

                let (start, finish) = (at(0), at(0) + SEC * 10);

                let ends = TimeInterval::new(Some(start), Some(start + SEC * 10), None);
                assert_eq!(ends.duration(), Some(&(SEC * 10)));

                let from_start: TimeInterval = (start, SEC * 10).into();
                assert_eq!(from_start.finished(), Some(&(start + SEC * 10)));

                let from_finish: TimeInterval = (SEC * 10, finish).into();
                assert_eq!(from_finish.started(), Some(&(finish - SEC * 10)));

                let swapped: TimeInterval = [start + SEC * 10, start].into();
                assert_eq!((swapped.started(), swapped.duration()), (Some(&start), Some(&(SEC * 10))), "a start after the finish is swapped");

                let lone: TimeInterval = start.into();
                assert_eq!((lone.started(), lone.finished(), lone.duration()), (Some(&start), None, None), "a lone start stays the start");

            }

            #[test]
            fn a_static_stopwatch_fills_each_value_once() {

                static WATCH: TimeInterval = TimeInterval::default();

                assert!(!WATCH.has_started() && WATCH.elapsed().is_zero() && WATCH.to_string() == "not started");
                assert_eq!(WATCH.duration(), None);

                let start = *WATCH.start();
                assert_eq!(*WATCH.start(), start, "a second start changes nothing");

                assert_eq!(WATCH.duration(), None, "asking for the duration doesn't stop it");
                assert!(WATCH.is_running() && WATCH.remaining().is_none());

                std::thread::sleep(Duration::from_millis(20));

                let finish = *WATCH.finish();
                assert_eq!(*WATCH.finish(), finish, "a second finish changes nothing");
                assert!(!WATCH.finish_after(SEC) && WATCH.is_over());

                let length = *WATCH.duration().unwrap();
                assert!(length >= Duration::from_millis(20) && length == finish - start);

                std::thread::sleep(Duration::from_millis(10));
                assert_eq!(WATCH.elapsed(), length, "elapsed stops counting at the finish");

            }

            #[test]
            fn a_duration_given_first_becomes_a_deadline_on_start() {

                let timer: TimeInterval = (SEC * 5).into();

                assert!(timer.started().is_none() && timer.finished().is_none());

                let start = *timer.start();

                assert_eq!(timer.finished(), Some(&(start + SEC * 5)));
                assert!(timer.remaining().unwrap() > SEC * 4);

            }

            #[test]
            fn a_deadline_counts_down() {

                let (past, live, future) = (between(-20, -10), between(-10, 30), between(10, 20));

                assert!(past.is_over() && past.has_started() && !past.is_running());
                assert!(live.is_running() && !live.is_over());
                assert!(!future.has_started() && !future.is_running() && !future.is_over());

                assert_eq!((past.remaining(), future.elapsed(), live.overrun()), (Some(Duration::ZERO), Duration::ZERO, Duration::ZERO));
                assert!(live.remaining().unwrap() > SEC * 29 && live.remaining().unwrap() <= SEC * 30);
                assert!(past.overrun() >= SEC * 10 && past.elapsed() == SEC * 10);

                assert_eq!((past.progress(), future.progress()), (Some(1.0), Some(0.0)));
                assert!((live.progress().unwrap() - 0.25).abs() < 0.01);
                assert_eq!(between(5, 5).progress(), Some(1.0), "an empty interval is complete");
                assert_eq!(TimeInterval::default().progress(), None);

            }

            #[test]
            fn the_setters_replace_and_refuse_impossible_ends() {

                let mut interval = between(0, 10);
                let (start, finish) = (*interval.started().unwrap(), *interval.finished().unwrap());

                assert!(interval.set_start(finish + SEC).is_err() && interval.set_finish(start - SEC).is_err());
                assert_eq!((interval.started(), interval.finished()), (Some(&start), Some(&finish)), "a refused set changes nothing");

                assert_eq!(interval.set_start(start + SEC * 4).unwrap(), Some(start));
                assert_eq!(interval.duration(), Some(&(SEC * 6)));

                assert_eq!(interval.set_duration(SEC * 2).unwrap(), Some(SEC * 6));
                assert_eq!(interval.finished(), Some(&(start + SEC * 6)), "with a start, the finish moves to fit");

                assert_eq!(interval.set_finish(start + SEC * 9).unwrap(), Some(start + SEC * 6));
                assert_eq!(interval.duration(), Some(&(SEC * 5)));

                assert!(interval.set_duration(Duration::MAX).is_err());

                interval.reset();
                assert_eq!((interval.started(), interval.finished(), interval.duration()), (None, None, None));

            }

            #[test]
            fn the_lazy_fills_never_panic() {

                let endless: TimeInterval = Duration::MAX.into();
                endless.start();
                assert!(!endless.is_over() && endless.remaining().unwrap() > TimeInterval::YEAR * 99);

                let never = TimeInterval::default();
                assert!(never.finish_after(Duration::MAX) && !never.is_over());

                let ahead: TimeInterval = at(10).into();
                assert!(!ahead.finish_at(at(5)) || ahead.duration() == Some(&Duration::ZERO), "a finish before the start is pulled up to it");
                assert_eq!(ahead.finish(), ahead.start(), "finishing before a start still to come lands on the start");

            }

            #[test]
            fn comparing_intervals() {

                let (a, b, c) = (between(0, 10), between(5, 15), between(20, 30));

                assert!(a.overlaps(&b) && b.overlaps(&a) && !a.overlaps(&c));

                let next: TimeInterval = (*a.finished().unwrap()).into();
                assert!(!a.overlaps(&next) && !next.overlaps(&a), "touching end to start is not overlapping");

                let open: TimeInterval = at(25).into();
                assert!(open.overlaps(&c) && !open.overlaps(&a), "no finish means open-ended");
                assert!(!TimeInterval::default().overlaps(&a));

                assert!(a.contains(a.started().unwrap()) && !a.contains(a.finished().unwrap()));
                assert!(open.contains(&at(1000)) && !TimeInterval::default().contains(&at(0)));

            }

            #[test]
            fn sleep_and_display() {

                let interval = TimeInterval::default();

                interval.finish_after(Duration::from_millis(30));
                interval.sleep_remaining();
                assert!(interval.is_over() && interval.to_string().starts_with("30ms (over by "), "{interval}");

                let text = between(-2, 8).to_string();
                assert!(text.starts_with("2") && text.ends_with("s of 10s"), "{text}");

                let running: TimeInterval = at(-3).into();
                assert!(running.to_string().starts_with("3"), "{running}");

            }

        }

    }

    mod take_once {

        use super::*;
        use std::cell::*;
        use std::sync::atomic::*;

        impl<T> TakeOnce<T> {

            pub const fn new(value: T) -> Self {

                return Self {value: UnsafeCell::new(Some(value)), taken: AtomicBool::new(false)};

            }

            /// Starts out already taken.
            pub const fn empty() -> Self {

                return Self {value: UnsafeCell::new(None), taken: AtomicBool::new(true)};

            }

            /// Looks at (or edits) the value without consuming it. `&mut self` proves no one else can `take` meanwhile.
            pub const fn get_mut(&mut self) -> Option<&mut T> {return self.value.get_mut().as_mut();}

            /// `Some` for the first caller, `None` for every later one.
            pub fn take(&self) -> Option<T> {

                if self.taken.swap(true, Ordering::AcqRel) {return None;}

                // SAFETY: only the one caller that flipped `taken` gets here, and nothing else reaches the cell through `&self`.
                return unsafe {(*self.value.get()).take()};

            }

            /// Whether `take` has been claimed. Another thread may claim it right after this returns false.
            pub fn is_taken(&self) -> bool {return self.taken.load(Ordering::Acquire);}

            /// Puts a value back, returning the one that was still there, if any.
            pub fn replace(&mut self, value: T) -> Option<T> {

                *self.taken.get_mut() = false;

                return self.value.get_mut().replace(value);

            }

            pub fn into_inner(self) -> Option<T> {return self.value.into_inner();}

        }

        // `take` moves the value to the calling thread, so `T: Send`; no `&T` is ever handed out, so not `T: Sync`.
        unsafe impl<T: Send> Sync for TakeOnce<T> {}

        impl<T> Default for TakeOnce<T> {fn default() -> Self {return Self::empty();}}

        const impl<T> From<T> for TakeOnce<T> {fn from(value: T) -> Self {return Self::new(value);}}

        impl<T> std::fmt::Debug for TakeOnce<T> {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                
                return write!(f, "TakeOnce {{taken: {}}}", self.is_taken());
            
            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            #[test]
            fn only_one_thread_gets_the_value() {

                static ONCE: TakeOnce<String> = TakeOnce::new(String::new());

                let got: usize = std::thread::scope(|scope| {

                    let handles: Vec<_> = (0..8).map(|_| scope.spawn(|| ONCE.take().is_some() as usize)).collect();

                    return handles.into_iter().map(|handle| handle.join().unwrap()).sum();

                });

                assert_eq!(got, 1);
                assert!(ONCE.is_taken() && ONCE.take().is_none());

            }

            #[test]
            fn exclusive_access_looks_inside_and_refills() {

                let mut once = TakeOnce::new(vec![1]);

                once.get_mut().unwrap().push(2);
                assert!(!once.is_taken());
                assert_eq!(once.take(), Some(vec![1, 2]));
                assert!(once.get_mut().is_none());

                assert_eq!(once.replace(vec![3]), None);
                assert_eq!(once.into_inner(), Some(vec![3]));

                assert!(TakeOnce::<u8>::default().take().is_none());

            }

        }

    }

    mod lock_file {

        use super::*;

        pub struct Held<'a> {guard: MutexGuard<'a, Option<File>>}

        impl LockFile {

            pub const HOOK_WAIT: Duration = Duration::from_millis(250);
            pub const HUMAN_WAIT: Duration = Duration::from_secs(5);
            const POLL: Duration = Duration::from_millis(2);
            
            pub const fn new(path: &'static str) -> Self {return Self {path, file: Mutex::new(None)};}

            pub const fn path(&self) -> &'static str {return self.path;}

            pub fn acquire(&self, wait: Duration) -> Attempt<Held<'_>> {

                let mut guard = self.file.lock().unwrap_or_else(|e| e.into_inner());

                if guard.is_none() {

                    if let Some(dir) = std::path::Path::new(self.path).parent() {

                        std::fs::create_dir_all(dir)?;

                    }

                    *guard = Some(OpenOptions::new().read(true).write(true).create(true).open(self.path)?);

                }

                let deadline = Instant::now() + wait;

                loop {

                    let f = guard.as_ref().expect("opened directly above");

                    match f.try_lock() {

                        Result::Ok(()) => break,
                        
                        Result::Err(TryLockError::Error(e)) => return Err(e.into()),

                        Result::Err(TryLockError::WouldBlock) => {

                            if Instant::now() >= deadline {

                                match Self::holder(self.path) {

                                    Some(pid) => Panic!("Lock '{}' held by pid {} for over {}ms", self.path, pid, wait.as_millis()),
                                    None => Panic!("Lock '{}' held for over {}ms by a process that left no pid", self.path, wait.as_millis()),

                                }

                            }

                            std::thread::sleep(Self::POLL);

                        }

                    }

                }
                
                if let Some(mut f) = guard.as_ref() {
                    
                    use std::io::{Seek, Write};

                    let _ = f.set_len(0);
                    let _ = f.seek(std::io::SeekFrom::Start(0));
                    let _ = f.write_all(format!("{}\n", std::process::id()).as_bytes());

                }

                return Ok(Held {guard});

            }
            
            fn holder(path: &str) -> Option<u32> {return std::fs::read_to_string(path).ok()?.trim().parse().ok();}

        }

        impl Drop for Held<'_> {

            fn drop(&mut self) {

                if let Some(f) = self.guard.as_ref() {
                    
                    let _ = f.set_len(0);
                    let _ = f.unlock();

                }

            }

        }

    }

    mod serialize_iter {

        use super::*;

        impl<'a,T,I: Iterator> IterSerializable<'a,T,I> {

            pub fn new(map: &'a T, as_iter: fn(&'a T) -> I) -> Self {return Self {map, as_iter};}

        }

        impl<T,I: Iterator> serde::Serialize for IterSerializable<'_,T,I> where I::Item: serde::Serialize {

            fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok,S::Error> {

                return serializer.collect_seq((self.as_iter)(self.map));

            }

        }

    }

    mod logger {

        use super::*;

        pub type Write = Box<dyn std::io::Write + Send>;

        /// The process-wide log written by `Log!`: give it a writer with `set` before the first `Log!`, or the first log falls back to `<exe>.log` beside the executable (truncated on each run) and that choice is then fixed.
        pub static LOGGER: Logger = Logger::new();

        pub struct Logger {state: OnceLock<Mutex<Write>>}

        impl Logger {

            pub const fn new() -> Self {return Self {state: OnceLock::new()};}

            /// Fails if a writer is already set, or if a log already fell back to the default.
            pub fn set(&self, writer: Write) -> Attempt<()> {

                return match self.state.set(Mutex::new(writer)) {

                    Result::Ok(()) => Ok(()),

                    Result::Err(_) => Err!("Logger already set (by an earlier `set`, or a log fell back to the default first)"),

                };

            }

            /// Logs to the file at `path` (parents created, truncated so each run starts fresh).
            pub fn set_path(&self, path: impl AsRef<Path>) -> Attempt<()> {
                
                return self.set(Box::new(Self::open(path.as_ref())?));
            
            }

            /// Writes every line in full and flushes, so a buffered writer loses nothing at exit (statics are never dropped).
            pub fn log(&self, msg: impl std::fmt::Display) -> Attempt<()> {

                let mut writer = self.__get()?.lock().unwrap_or_else(|e| e.into_inner());

                writeln!(writer, "{msg}")?;
                writer.flush()?;

                return Ok(());

            }

            pub fn log_and_print(&self, msg: impl std::fmt::Display) -> Attempt<()> {println!("{msg}"); return self.log(msg);}

            fn open(path: &Path) -> Attempt<File> {

                if let Some(dir) = path.parent() && !dir.as_os_str().is_empty() {
                    
                    std::fs::create_dir_all(dir)?;
                
                }

                return Ok(OpenOptions::new().create(true).write(true).truncate(true).open(path)?);

            }

            fn __get(&self) -> Attempt<&Mutex<Write>> {

                return Ok(self.state.get_or_try_init(|| {

                    let file = Self::open(&std::env::current_exe()?.with_extension("log"))?;

                    return Result::<_,Fail>::Ok(Mutex::new(Box::new(file) as Write));

                })?);

            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            fn dir(name: &str) -> std::path::PathBuf {return std::env::temp_dir().join(format!("util_logger_{name}_{}", std::process::id()));}

            #[test]
            fn set_path_creates_parents_truncates_then_appends() {

                let file = dir("path").join("sub/Logs.txt");
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, "previous run\n").unwrap();

                let logger = Logger::new();
                logger.set_path(&file).unwrap();
                logger.log("one").unwrap();
                logger.log(format!("two {}", 2)).unwrap();

                assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\ntwo 2\n");

                std::fs::remove_dir_all(dir("path")).unwrap();

            }

            /// Any writer works; a shared buffer stands in for "whatever you want".
            #[test]
            fn any_writer_and_set_is_once_only() {

                #[derive(Clone)]
                struct Shared(std::sync::Arc<Mutex<Vec<u8>>>);

                impl std::io::Write for Shared {

                    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {self.0.lock().unwrap().extend_from_slice(buf); return Result::Ok(buf.len());}

                    fn flush(&mut self) -> std::io::Result<()> {return Result::Ok(());}

                }

                let buf = Shared(Default::default());
                let logger = Logger::new();

                logger.set(Box::new(buf.clone())).unwrap();
                logger.log("hi").unwrap();

                assert!(logger.set(Box::new(std::io::sink())).is_err());
                assert_eq!(&*buf.0.lock().unwrap(), b"hi\n");

            }

        }

    }

    mod temp_guard {

        use super::*;

        impl Drop for TempGuard<'_> {

            fn drop(&mut self) {if self.exists() {let _ = std::fs::remove_file(self.as_ref());}}

        }

        impl std::ops::Deref for TempGuard<'_> {type Target = std::path::Path; fn deref(&self) -> &Self::Target {return self.as_ref();}}

        impl AsRef<std::path::Path> for TempGuard<'_> {
            
            fn as_ref(&self) -> &std::path::Path {
                
                return match self {

                    Self::Owned(p) => p.as_ref(),
                    Self::Borrowed(p) => p,

                };

            }

        }

        impl From<std::path::PathBuf> for TempGuard<'_> {fn from(path: std::path::PathBuf) -> Self {return Self::Owned(path);}}

        impl<'a> From<&'a std::path::Path> for TempGuard<'a> {fn from(path: &'a std::path::Path) -> Self {return Self::Borrowed(path);}}
        impl<'a> From<&'a std::path::PathBuf> for TempGuard<'a> {fn from(path: &'a std::path::PathBuf) -> Self {return Self::Borrowed(path.as_ref());}}

    }

}

/// Scratch collections of references that keep their capacity between uses.
pub mod brw {

    use super::*;
    use std::borrow::Borrow;
    use std::hash::{Hash, Hasher};
    use std::marker::PhantomData;

    // Vec -----------------------------------------------------------------------------------------------------------------------------------------------

    /// A `Vec` of references kept for its capacity, so a borrowed list costs no allocation once it has grown: each `fill` lends a new set, for as long as what they borrow.
    /// `T` may be unsized (`BrwVec<dyn Node>`, `BrwVec<str>`); to share one across threads a trait object has to say so (`dyn Node + Sync`).
    /// A trait object type written without a lifetime is `+ 'static`, so the objects themselves may borrow nothing; it is the references to them that are short-lived.
    #[repr(transparent)]
    pub struct BrwVec<T: ?Sized>{vec: Vec<*const T>}
    /// One filling of a `BrwVec`: `push`/`extend` as often as needed, then `finish` hands out the slice, once.
    /// `'v` is how long the `BrwVec` is borrowed, `'a` how long the items live; the items only have to outlive the borrow.
    pub struct BrwFillVec<'v,'a,T: ?Sized> {vec: &'v mut BrwVec<T>, items: std::marker::PhantomData<&'a T>}

    // VecDeque ------------------------------------------------------------------------------------------------------------------------------------------

    /// As `BrwVec`, for a double-ended queue of references: a work list whose capacity outlives each use of it.
    /// A filling pushes and pops at both ends, and can lend what is left as slices.
    #[repr(transparent)]
    pub struct BrwDeque<T: ?Sized> {deque: VecDeque<*const T>}
    /// One filling of a `BrwDeque`: push and pop at either end as often as needed. `finish` lends what is left.
    pub struct BrwFillDeque<'v,'a,T: ?Sized> {deque: &'v mut BrwDeque<T>, items: PhantomData<&'a T>}

    // HashMap -------------------------------------------------------------------------------------------------------------------------------------------

    /// As `BrwVec`, for a map from owned keys to references. The map itself is never lent: nothing promises that a map
    /// of pointers and a map of references are laid out alike, so each reference is handed out one at a time, through a view.
    #[repr(transparent)]
    pub struct BrwMap<K,T: ?Sized> {map: HashMap<K,*const T>}
    /// One filling of a `BrwMap`: `insert` as often as needed, then `finish` hands out a read-only view of it.
    pub struct BrwFillMap<'v,'a,K,T: ?Sized> {map: &'v mut BrwMap<K,T>, items: PhantomData<&'a T>}
    /// A filled `BrwMap`, for looking things up. It is a pair of references, so it is `Copy`: pass it around freely.
    pub struct BrwViewMap<'v,'a,K,T: ?Sized> {map: &'v BrwMap<K,T>, items: PhantomData<&'a T>}

    // HashSet -------------------------------------------------------------------------------------------------------------------------------------------

    /// As `BrwVec`, for a set of references, told apart by what they point at (as a `HashSet<&T>` is), not by where.
    #[repr(transparent)]
    pub struct BrwSet<T: ?Sized> {set: HashSet<set::ByValue<T>>}
    /// One filling of a `BrwSet`: `insert` as often as needed, then `finish` hands out a read-only view of it.
    pub struct BrwFillSet<'v,'a,T: ?Sized> {set: &'v mut BrwSet<T>, items: PhantomData<&'a T>}
    /// A filled `BrwSet`, for asking what is in it. It is a pair of references, so it is `Copy`: pass it around freely.
    pub struct BrwViewSet<'v,'a,T: ?Sized> {set: &'v BrwSet<T>, items: PhantomData<&'a T>}

    mod borrow_deque {

        use super::*;

        impl<T: ?Sized> BrwDeque<T> {

            pub const fn new() -> Self {return Self {deque: VecDeque::new()};}

            pub fn with_capacity(capacity: usize) -> Self {return Self {deque: VecDeque::with_capacity(capacity)};}

            pub fn capacity(&self) -> usize {return self.deque.capacity();}

            /// Empties it and begins a filling.
            pub fn start<'v,'a>(&'v mut self) -> BrwFillDeque<'v,'a,T> {

                self.deque.clear();

                return BrwFillDeque {deque: self, items: PhantomData};

            }

        }

        // SAFETY: what it holds between fillings is never read, and a filling lends only references to `T` it was given
        unsafe impl<T: ?Sized + Sync> Send for BrwDeque<T> {}
        unsafe impl<T: ?Sized + Sync> Sync for BrwDeque<T> {}

        impl<T: ?Sized> Default for BrwDeque<T> {fn default() -> Self {return Self::new();}}

        mod fill {

            use super::*;

            // SAFETY, for every `&*` and cast below: `start` cleared the deque, so each pointer in it came from a `&'a T`
            // pushed during this filling, and the deque stays mutably borrowed for 'v, which 'a outlives.
            impl<'v,'a,T: ?Sized> BrwFillDeque<'v,'a,T> {

                pub fn push_back(&mut self, item: &'a T) {self.deque.deque.push_back(item as *const T);}

                pub fn push_front(&mut self, item: &'a T) {self.deque.deque.push_front(item as *const T);}

                pub fn pop_front(&mut self) -> Option<&'a T> {return self.deque.deque.pop_front().map(|item| unsafe {&*item});}

                pub fn pop_back(&mut self) -> Option<&'a T> {return self.deque.deque.pop_back().map(|item| unsafe {&*item});}

                pub fn front(&self) -> Option<&'a T> {return self.deque.deque.front().map(|item| unsafe {&**item});}

                pub fn back(&self) -> Option<&'a T> {return self.deque.deque.back().map(|item| unsafe {&**item});}

                pub fn len(&self) -> usize {return self.deque.deque.len();}

                pub fn is_empty(&self) -> bool {return self.deque.deque.is_empty();}

                /// What is in it now, front to back, as the two stretches a deque is stored in (the second is often empty).
                pub fn as_slices(&self) -> (&[&'a T], &[&'a T]) {

                    let (front, back) = self.deque.deque.as_slices();

                    // *const T and &T share a layout, wide ones too.
                    return unsafe {(std::slice::from_raw_parts(front.as_ptr() as *const &'a T, front.len()), std::slice::from_raw_parts(back.as_ptr() as *const &'a T, back.len()))};

                }

                /// Ends the filling and lends what is left, front to back, as the two stretches a deque is stored in.
                pub fn finish(self) -> (&'v [&'a T], &'v [&'a T]) {

                    let deque: &'v BrwDeque<T> = self.deque;
                    let (front, back) = deque.deque.as_slices();

                    return unsafe {(std::slice::from_raw_parts(front.as_ptr() as *const &'a T, front.len()), std::slice::from_raw_parts(back.as_ptr() as *const &'a T, back.len()))};

                }

                /// As `finish`, with everything moved into one stretch first, so it is one slice, and one that can be reordered.
                pub fn finish_contiguous(self) -> &'v mut [&'a T] {

                    let deque: &'v mut BrwDeque<T> = self.deque;
                    let slice = deque.deque.make_contiguous();

                    return unsafe {std::slice::from_raw_parts_mut(slice.as_mut_ptr() as *mut &'a T, slice.len())};

                }

            }

            impl<'a,T: ?Sized> Extend<&'a T> for BrwFillDeque<'_,'a,T> {

                fn extend<I: IntoIterator<Item = &'a T>>(&mut self, items: I) {self.deque.deque.extend(items.into_iter().map(|item| item as *const T));}

            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            trait Node {fn children(&self) -> &[Box<dyn Node + Sync>]; fn name(&self) -> &str;}

            struct Tree(&'static str, Vec<Box<dyn Node + Sync>>);
            struct Leaf(&'static str);

            impl Node for Tree {fn children(&self) -> &[Box<dyn Node + Sync>] {return &self.1;} fn name(&self) -> &str {return self.0;}}
            impl Node for Leaf {fn children(&self) -> &[Box<dyn Node + Sync>] {return &[];} fn name(&self) -> &str {return self.0;}}

            /// Breadth first, with the deque as the work list.
            /// The object type has to be spelled `+ 'static` here: left out behind a reference, it would be tied to the reference's own lifetime, which the deque's type is not.
            fn walk(queue: &mut BrwDeque<dyn Node + Sync>, root: &(dyn Node + Sync + 'static)) -> Vec<String> {

                let mut seen = Vec::new();
                let mut fill = queue.start();

                fill.push_back(root);

                while let Some(node) = fill.pop_front() {

                    seen.push(node.name().to_string());
                    fill.extend(node.children().iter().map(|child| &**child));

                }

                return seen;

            }

            #[test]
            fn a_work_list_of_trait_objects_keeps_its_capacity_between_walks() {

                static QUEUE: Mutex<BrwDeque<dyn Node + Sync>> = Mutex::new(BrwDeque::new());

                let mut queue = QUEUE.lock().unwrap();

                let seen = {

                    let first = Tree("a", vec![Box::new(Tree("b", vec![Box::new(Leaf("d")), Box::new(Leaf("e"))])), Box::new(Leaf("c"))]);

                    walk(&mut queue, &first)

                };

                assert_eq!(seen, ["a", "b", "c", "d", "e"]);

                // The first tree is gone; its pointers are cleared before anything reads them.
                let capacity = queue.capacity();
                let second = Tree("x", vec![Box::new(Leaf("y"))]);

                assert_eq!(walk(&mut queue, &second), ["x", "y"]);
                assert_eq!(queue.capacity(), capacity, "no new allocation");

            }

            #[test]
            fn both_ends_and_what_is_left() {

                let (one, two, three, four) = (1u32, 2u32, 3u32, 4u32);
                let mut deque = BrwDeque::with_capacity(4);

                let mut fill = deque.start();
                assert!(fill.is_empty() && fill.front().is_none());

                fill.push_back(&two);
                fill.push_back(&three);
                fill.push_front(&one);
                fill.extend([&four]);

                assert_eq!((fill.len(), fill.front(), fill.back()), (4, Some(&1), Some(&4)));
                assert_eq!((fill.pop_back(), fill.pop_front()), (Some(&4), Some(&1)));

                let (front, back) = fill.as_slices();
                assert_eq!([front, back].concat(), [&2, &3]);

                fill.push_front(&four);

                let (front, back) = fill.finish();
                assert_eq!([front, back].concat(), [&4, &2, &3]);

                let mut fill = deque.start();
                fill.extend([&three, &one, &two]);

                let lent = fill.finish_contiguous();
                lent.sort();
                assert_eq!(lent, [&1, &2, &3]);

            }

        }

    }

    mod borrow_map {

        use super::*;

        impl<K,T: ?Sized> BrwMap<K,T> {

            pub fn new() -> Self {return Self {map: HashMap::new()};}

            pub fn with_capacity(capacity: usize) -> Self {return Self {map: HashMap::with_capacity(capacity)};}

            pub fn capacity(&self) -> usize {return self.map.capacity();}

            /// Empties it and begins a filling.
            pub fn start<'v,'a>(&'v mut self) -> BrwFillMap<'v,'a,K,T> {

                self.map.clear();

                return BrwFillMap {map: self, items: PhantomData};

            }

        }

        // SAFETY: what it holds between fillings is never read, and a filling lends only references to `T` it was given
        unsafe impl<K: Send,T: ?Sized + Sync> Send for BrwMap<K,T> {}
        unsafe impl<K: Sync,T: ?Sized + Sync> Sync for BrwMap<K,T> {}

        impl<K,T: ?Sized> Default for BrwMap<K,T> {fn default() -> Self {return Self::new();}}

        mod fill {

            use super::*;

            // SAFETY, for every `&*` below: `start` cleared the map, so each pointer in it came from a `&'a T` inserted
            // during this filling, and the map stays borrowed for 'v, which 'a outlives.
            impl<'v,'a,K: Hashable,T: ?Sized> BrwFillMap<'v,'a,K,T> {

                /// Returns what this filling had under `key` before, if anything.
                pub fn insert(&mut self, key: K, item: &'a T) -> Option<&'a T> {

                    return self.map.map.insert(key, item as *const T).map(|old| unsafe {&*old});

                }

                pub fn remove<Q: Hashable + ?Sized>(&mut self, key: &Q) -> Option<&'a T> where K: Borrow<Q> {

                    return self.map.map.remove(key).map(|old| unsafe {&*old});

                }

                /// Looks things up while the filling is still open.
                pub fn view(&self) -> BrwViewMap<'_,'a,K,T> {return BrwViewMap {map: self.map, items: PhantomData};}

                /// Ends the filling. Taking `self` is what makes this once-only.
                pub fn finish(self) -> BrwViewMap<'v,'a,K,T> {return BrwViewMap {map: self.map, items: PhantomData};}

            }

            impl<'a,K: Hashable,T: ?Sized> Extend<(K,&'a T)> for BrwFillMap<'_,'a,K,T> {

                fn extend<I: IntoIterator<Item = (K,&'a T)>>(&mut self, items: I) {

                    self.map.map.extend(items.into_iter().map(|(key, item)| (key, item as *const T)));

                }

            }

        }

        mod view {

            use super::*;

            impl<'v,'a,K,T: ?Sized> BrwViewMap<'v,'a,K,T> {

                pub fn len(self) -> usize {return self.map.map.len();}

                pub fn is_empty(self) -> bool {return self.map.map.is_empty();}

                pub fn iter(self) -> impl Iterator<Item = (&'v K,&'a T)> {return self.map.map.iter().map(|(key, item)| (key, unsafe {&**item}));}

                pub fn keys(self) -> impl Iterator<Item = &'v K> {return self.map.map.keys();}

                pub fn values(self) -> impl Iterator<Item = &'a T> {return self.map.map.values().map(|item| unsafe {&**item});}

            }

            impl<'v,'a,K: Hashable,T: ?Sized> BrwViewMap<'v,'a,K,T> {

                pub fn get<Q: Hashable + ?Sized>(self, key: &Q) -> Option<&'a T> where K: Borrow<Q> {

                    return self.map.map.get(key).map(|item| unsafe {&**item});

                }

                pub fn contains_key<Q: Hashable + ?Sized>(self, key: &Q) -> bool where K: Borrow<Q> {return self.map.map.contains_key(key);}

            }

            impl<K,T: ?Sized> Copy for BrwViewMap<'_,'_,K,T> {}
            impl<K,T: ?Sized> Clone for BrwViewMap<'_,'_,K,T> {fn clone(&self) -> Self {return *self;}}

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            trait Named {fn name(&self) -> String;}

            struct Plain(u32);
            struct Loud(&'static str);

            impl Named for Plain {fn name(&self) -> String {return format!("plain {}", self.0);}}
            impl Named for Loud {fn name(&self) -> String {return self.0.to_uppercase();}}

            #[test]
            fn each_filling_is_a_new_map_in_the_old_allocation() {

                let mut map: BrwMap<String,dyn Named + Sync> = BrwMap::with_capacity(8);
                let capacity = map.capacity();

                {

                    let (seven, hello) = (Plain(7), Loud("hello"));
                    let mut fill = map.start();

                    assert!(fill.insert("a".to_string(), &seven).is_none());
                    fill.extend([("b".to_string(), &hello as &(dyn Named + Sync))]);

                    assert_eq!(fill.view().get("a").map(|item| item.name()), Some("plain 7".to_string()));
                    assert_eq!(fill.insert("a".to_string(), &hello).map(|old| old.name()), Some("plain 7".to_string()));
                    assert_eq!(fill.remove("b").map(|old| old.name()), Some("HELLO".to_string()));

                    let view = fill.finish();

                    assert_eq!((view.len(), view.contains_key("a"), view.contains_key("b")), (1, true, false));
                    assert_eq!(view.get("a").unwrap().name(), "HELLO");

                }

                // Those two are gone; their pointers are cleared before anything reads them.
                let nine = Plain(9);
                let mut fill = map.start();

                assert!(fill.view().is_empty());
                fill.insert("z".to_string(), &nine);

                let view = fill.finish();
                let copy = view;

                assert_eq!(view.iter().map(|(key, item)| format!("{key}={}", item.name())).collect::<Vec<_>>(), ["z=plain 9"]);
                assert_eq!((copy.keys().count(), copy.values().count()), (1, 1));
                assert_eq!(map.capacity(), capacity, "no new allocation");

            }

            /// What a lookup returns lives as long as the items, not as long as the view.
            #[test]
            fn lent_items_outlive_the_view_and_cross_threads() {

                static ITEMS: [u32; 2] = [10, 20];

                let shared = Mutex::new(BrwMap::<u8,u32>::new());

                let found: &'static u32 = std::thread::scope(|scope| scope.spawn(|| {

                    let mut map = shared.lock().unwrap();
                    let mut fill = map.start();

                    fill.extend([(1, &ITEMS[0]), (2, &ITEMS[1])]);

                    return fill.finish().get(&2).unwrap();

                }).join().unwrap());

                assert_eq!(*found, 20);

            }

        }

    }

    mod set {

        use super::*;

        /// A pointer that hashes and compares as what it points at. Only ever built from a live reference, and
        /// only hashed or compared while a filling is open, which is when every one in the set is still live.
        #[repr(transparent)]
        pub struct ByValue<T: ?Sized>(*const T);

        // Nothing here may make the set hash what it holds outside a filling: no `reserve`, no `shrink`. `clear`
        // (in `start`) and dropping it touch no item.
        impl<T: ?Sized> BrwSet<T> {

            pub fn new() -> Self {return Self {set: HashSet::new()};}

            pub fn with_capacity(capacity: usize) -> Self {return Self {set: HashSet::with_capacity(capacity)};}

            pub fn capacity(&self) -> usize {return self.set.capacity();}

            /// Empties it and begins a filling.
            pub fn start<'v,'a>(&'v mut self) -> BrwFillSet<'v,'a,T> {

                self.set.clear();

                return BrwFillSet {set: self, items: PhantomData};

            }

        }

        // SAFETY: what it holds between fillings is never read, hashed or compared, and a filling lends only references to `T` it was given
        unsafe impl<T: ?Sized + Sync> Send for BrwSet<T> {}
        unsafe impl<T: ?Sized + Sync> Sync for BrwSet<T> {}

        impl<T: ?Sized> Default for BrwSet<T> {fn default() -> Self {return Self::new();}}

        mod fill {

            use super::*;

            // SAFETY, for every `&*` below and for `ByValue`: `start` cleared the set, so each pointer in it came from a
            // `&'a T` inserted during this filling, and the set stays borrowed for 'v, which 'a outlives.
            impl<'v,'a,T: ?Sized + Hashable> BrwFillSet<'v,'a,T> {

                /// False if something equal was already in; the one already there is kept.
                pub fn insert(&mut self, item: &'a T) -> bool {return self.set.set.insert(ByValue(item as *const T));}

                /// Takes out whatever is equal to `item`, which needn't be the same object.
                pub fn remove(&mut self, item: &T) -> bool {return self.set.set.remove(&ByValue(item as *const T));}

                /// Asks what is in it while the filling is still open.
                pub fn view(&self) -> BrwViewSet<'_,'a,T> {return BrwViewSet {set: self.set, items: PhantomData};}

                /// Ends the filling. Taking `self` is what makes this once-only.
                pub fn finish(self) -> BrwViewSet<'v,'a,T> {return BrwViewSet {set: self.set, items: PhantomData};}

            }

            impl<'a,T: ?Sized + Hashable> Extend<&'a T> for BrwFillSet<'_,'a,T> {

                fn extend<I: IntoIterator<Item = &'a T>>(&mut self, items: I) {self.set.set.extend(items.into_iter().map(|item| ByValue(item as *const T)));}

            }

        }

        mod view {

            use super::*;

            impl<'v,'a,T: ?Sized> BrwViewSet<'v,'a,T> {

                pub fn len(self) -> usize {return self.set.set.len();}

                pub fn is_empty(self) -> bool {return self.set.set.is_empty();}

                /// In no particular order.
                pub fn iter(self) -> impl Iterator<Item = &'a T> {return self.set.set.iter().map(|item| unsafe {&*item.0});}

            }

            impl<'v,'a,T: ?Sized + Hashable> BrwViewSet<'v,'a,T> {

                pub fn contains(self, item: &T) -> bool {return self.set.set.contains(&ByValue(item as *const T));}

                /// The one in the set that equals `item`.
                pub fn get(self, item: &T) -> Option<&'a T> {return self.set.set.get(&ByValue(item as *const T)).map(|found| unsafe {&*found.0});}

            }

            impl<T: ?Sized> Copy for BrwViewSet<'_,'_,T> {}
            impl<T: ?Sized> Clone for BrwViewSet<'_,'_,T> {fn clone(&self) -> Self {return *self;}}

        }

        mod by_value {

            use super::*;

            impl<T: ?Sized + Hash> Hash for ByValue<T> {fn hash<H: Hasher>(&self, state: &mut H) {unsafe {(*self.0).hash(state);}}}
            impl<T: ?Sized + PartialEq> PartialEq for ByValue<T> {fn eq(&self, other: &Self) -> bool {return unsafe {*self.0 == *other.0};}}
            impl<T: ?Sized + Eq> Eq for ByValue<T> {}

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            #[test]
            fn told_apart_by_value_and_refilled_in_the_old_allocation() {

                let mut set: BrwSet<str> = BrwSet::with_capacity(8);
                let capacity = set.capacity();

                {

                    let (pear, other_pear, fig) = ("pear".to_string(), "pear".to_string(), "fig".to_string());
                    let mut fill = set.start();

                    assert!(fill.insert(&pear) && !fill.insert(&other_pear), "an equal item is the same item, wherever it lives");
                    fill.extend([fig.as_str(), "plum"]);

                    assert!(fill.view().contains("plum") && fill.remove("plum") && !fill.remove("plum"));

                    let view = fill.finish();

                    assert_eq!((view.len(), view.contains("pear"), view.contains("fig"), view.contains("plum")), (2, true, true, false));
                    assert!(std::ptr::eq(view.get("pear").unwrap(), pear.as_str()), "the first one in is the one kept");

                }

                // Those strings are gone; their pointers are cleared without being hashed or read.
                let kiwi = "kiwi".to_string();
                let mut fill = set.start();

                assert!(fill.view().is_empty());
                fill.insert(&kiwi);

                let view = fill.finish();
                let copy = view;

                assert_eq!((view.iter().collect::<Vec<_>>(), copy.len()), (vec!["kiwi"], 1));
                assert_eq!(set.capacity(), capacity, "no new allocation");

            }

            #[test]
            fn a_set_of_sized_items_across_threads() {

                static ITEMS: [(u32, u32); 3] = [(1, 2), (3, 4), (1, 2)];

                let shared = Mutex::new(BrwSet::<(u32, u32)>::new());

                let (len, found): (usize, &'static (u32, u32)) = std::thread::scope(|scope| scope.spawn(|| {

                    let mut set = shared.lock().unwrap();
                    let mut fill = set.start();

                    fill.extend(&ITEMS);

                    let view = fill.finish();

                    return (view.len(), view.get(&(3, 4)).unwrap());

                }).join().unwrap());

                assert_eq!((len, *found), (2, (3, 4)));

            }

        }

    }

    mod vec {

        use super::*;

        impl<T: ?Sized> BrwVec<T> {

            pub const fn new() -> Self {return Self {vec: Vec::new()};}

            pub fn with_capacity(capacity: usize) -> Self {return Self {vec: Vec::with_capacity(capacity)};}

            /// Lends `items` as a slice in one go. The same as `start`, `extend`, `finish`.
            pub fn fill<'v,'a>(&'v mut self, items: impl IntoIterator<Item = &'a T>) -> &'v [&'a T] {

                let mut fill = self.start();

                fill.extend(items);

                return fill.finish();

            }

            /// As `fill`, with a slice that can be reordered in place (`sort`, `swap`, ...).
            pub fn fill_mut<'v,'a>(&'v mut self, items: impl IntoIterator<Item = &'a T>) -> &'v mut [&'a T] {

                let mut fill = self.start();

                fill.extend(items);

                return fill.finish_mut();

            }

            /// Empties it and begins a filling that can take items in several steps.
            pub fn start<'v,'a>(&'v mut self) -> BrwFillVec<'v,'a,T> {

                self.vec.clear();

                return BrwFillVec {vec: self, items: std::marker::PhantomData};

            }

        }

        // SAFETY: what it holds between fills is never read, and a fill lends only references to `T` it was given
        unsafe impl<T: ?Sized + Sync> Send for BrwVec<T> {}
        unsafe impl<T: ?Sized + Sync> Sync for BrwVec<T> {}

        impl<T: ?Sized> Default for BrwVec<T> {fn default() -> Self {return Self {vec: Vec::new()};}}

        mod fill {

            use super::*;

            impl<'v,'a,T: ?Sized> BrwFillVec<'v,'a,T> {

                pub fn push(&mut self, item: &'a T) {self.vec.vec.push(item as *const T);}

                pub fn extend(&mut self, items: impl IntoIterator<Item = &'a T>) {

                    self.vec.vec.extend(items.into_iter().map(|item| item as *const T));

                }

                pub const fn len(&self) -> usize {return self.vec.vec.len();}

                pub const fn is_empty(&self) -> bool {return self.vec.vec.is_empty();}

                /// Ends the filling and lends everything pushed so far. Taking `self` is what makes this once-only.
                pub const fn finish(self) -> &'v [&'a T] {

                    let vec = &self.vec.vec;

                    // SAFETY: *const T and &T share a layout, wide ones too (for `dyn` and `str` both carry the same extra word). Every pointer came from a `&'a T` pushed during this filling
                    // (`start` cleared the rest), and the slice lives for 'v, which 'a outlives. The `BrwVec` stays
                    // mutably borrowed for 'v, so nothing else can touch the buffer meanwhile.
                    return unsafe {std::slice::from_raw_parts(vec.as_ptr() as *const &'a T, vec.len())};

                }

                /// As `finish`, with a slice that can be reordered in place (`sort`, `swap`, ...).
                pub const fn finish_mut(self) -> &'v mut [&'a T] {

                    let vec = &mut self.vec.vec;

                    // SAFETY: *const T and &T share a layout, wide ones too (for `dyn` and `str` both carry the same extra word). Every pointer came from a `&'a T` pushed during this filling
                    // (`start` cleared the rest), and the slice lives for 'v, which 'a outlives. The `BrwVec` stays
                    // mutably borrowed for 'v, so nothing else can touch the buffer meanwhile.
                    return unsafe {std::slice::from_raw_parts_mut(vec.as_mut_ptr() as *mut &'a T, vec.len())};

                }

                pub const fn as_slice(&self) -> &[&'a T] {

                    let vec = &self.vec.vec;

                    // SAFETY: as in `finish`; this borrow of the filling ends before anything else can be pushed.
                    return unsafe {std::slice::from_raw_parts(vec.as_ptr() as *const &'a T, vec.len())};

                }

                pub const fn as_mut_slice(&mut self) -> &mut [&'a T] {

                    let vec = &mut self.vec.vec;

                    // SAFETY: as in `finish_mut`; this borrow of the filling ends before anything else can be pushed.
                    return unsafe {std::slice::from_raw_parts_mut(vec.as_mut_ptr() as *mut &'a T, vec.len())};

                }

            }

            /// What has been pushed so far, as a slice: read it, or reorder it, before `finish`.
            impl<'a,T: ?Sized> std::ops::Deref for BrwFillVec<'_,'a,T> {type Target = [&'a T]; fn deref(&self) -> &Self::Target {return self.as_slice();}}
            impl<'a,T: ?Sized> std::ops::DerefMut for BrwFillVec<'_,'a,T> {fn deref_mut(&mut self) -> &mut Self::Target {return self.as_mut_slice();}}

            impl<'a,T: ?Sized> Extend<&'a T> for BrwFillVec<'_,'a,T> {

                fn extend<I: IntoIterator<Item = &'a T>>(&mut self, items: I) {BrwFillVec::extend(self, items);}

            }

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            #[test]
            fn each_fill_lends_a_new_set_and_keeps_the_capacity() {

                let mut scratch: BrwVec<String> = BrwVec::with_capacity(8);
                let buffer = scratch.vec.as_ptr();

                {

                    let first = vec![String::from("b"), String::from("a")];
                    let lent = scratch.fill_mut(&first);

                    lent.sort();
                    assert_eq!(lent, [&first[1], &first[0]]);

                }

                // `first` is gone; its pointers are still in the buffer, and are cleared before anything reads them.
                let second = vec![String::from("x"), String::from("y"), String::from("z")];
                let lent = scratch.fill(second.iter().filter(|item| *item != "y"));

                assert_eq!(lent, [&second[0], &second[2]]);
                assert_eq!(scratch.vec.as_ptr(), buffer, "no new allocation");

            }

            #[test]
            fn several_steps_then_one_slice() {

                let (evens, odds, extra) = (vec![2u32, 4], vec![1u32, 3], 9u32);
                let mut scratch = BrwVec::new();

                let mut fill = scratch.start();
                assert!(fill.is_empty());

                fill.extend(&evens);
                fill.push(&extra);
                fill.extend(odds.iter().filter(|n| **n > 1));
                assert_eq!(fill.len(), 4);

                let lent = fill.finish_mut();
                lent.sort();

                assert_eq!(lent, [&2, &3, &4, &9]);

                let mut fill = scratch.start();
                fill.extend(&evens);
                assert_eq!(fill.finish(), [&2, &4]);

                // Before `finish`, the filling reads and reorders as a slice, and takes the standard `Extend`.
                let mut fill = scratch.start();
                Extend::extend(&mut fill, [&extra, &evens[0]]);
                fill.sort();
                assert_eq!((fill.first(), fill.contains(&&9), &*fill), (Some(&&2), true, &[&2, &9][..]));

                fill[0] = &odds[0];
                fill.extend(odds.iter().chain(&evens).filter(|n| **n > 3));
                assert_eq!(fill.finish(), [&1, &9, &4]);

                // An abandoned filling leaves nothing behind for the next one.
                scratch.start().push(&extra);
                assert_eq!(scratch.fill(&odds), [&1, &3]);

            }

            /// The `BrwVec` is only borrowed while a slice is in use, however long the items themselves live.
            #[test]
            fn items_can_outlive_the_borrow() {

                static ITEMS: [u32; 3] = [3, 1, 2];

                let mut scratch = BrwVec::new();

                let first: u32 = scratch.fill(&ITEMS).iter().map(|n| **n).sum();
                let kept: &'static u32 = scratch.fill(&ITEMS)[0];
                let again = scratch.fill(&ITEMS).len();

                assert_eq!((first, *kept, again), (6, 3, 3));

            }

            trait Node {fn rank(&self) -> u32; fn name(&self) -> String;}

            struct Leaf(u32);
            struct Branch(&'static str);

            impl Node for Leaf {fn rank(&self) -> u32 {return self.0;} fn name(&self) -> String {return format!("leaf {}", self.0);}}
            impl Node for Branch {fn rank(&self) -> u32 {return self.0.len() as u32;} fn name(&self) -> String {return self.0.to_string();}}

            fn names(nodes: &[&dyn Node]) -> Vec<String> {return nodes.iter().map(|node| node.name()).collect();}

            /// Unsized items: references to two different types behind one trait, and to `str`.
            #[test]
            fn lends_trait_objects_and_strs() {

                let mut scratch: BrwVec<dyn Node> = BrwVec::new();

                let (seven, oak, one) = (Leaf(7), Branch("oak"), Leaf(1));

                let mut fill = scratch.start();
                fill.push(&seven);
                fill.extend([&oak as &dyn Node, &one]);
                fill.sort_by_key(|node| node.rank());

                assert_eq!(names(fill.finish()), ["leaf 1", "oak", "leaf 7"]);

                let buffer = scratch.vec.as_ptr();
                let (elm, two) = (Branch("elm tree"), Leaf(2));

                assert_eq!(names(scratch.fill_mut([&elm as &dyn Node, &two])), ["elm tree", "leaf 2"]);
                assert_eq!(scratch.vec.as_ptr(), buffer, "the second fill reused the first one's allocation");

                let mut words: BrwVec<str> = BrwVec::new();
                let lent = words.fill_mut(["pear", "apple", "fig"]);

                lent.sort();
                assert_eq!(lent, ["apple", "fig", "pear"]);

                // Shared across threads only when the object type says it can be.
                static SHARED: Mutex<BrwVec<dyn Node + Sync>> = Mutex::new(BrwVec::new());

                assert_eq!(SHARED.lock().unwrap().fill([&seven as &(dyn Node + Sync)]).len(), 1);

            }

            #[test]
            fn works_behind_a_lock_in_a_static() {

                static SCRATCH: Mutex<BrwVec<u32>> = Mutex::new(BrwVec::new());

                let items = [3, 1, 2];

                let mut scratch = SCRATCH.lock().unwrap();
                let lent = scratch.fill_mut(&items);

                lent.sort();
                assert_eq!(lent, [&1, &2, &3]);

            }

        }

    }

}

/// Reaching a node of a tree of mixed types by a path of keys, and getting it back as the caller's own trait.
///
/// The caller's own trait has `Node` as a supertrait, so every node gives its children itself, and one `impl Set` on a marker type names that trait and its keys (see the example on `Set`).
/// A node that sits in the tree is handed over as its reference, and one built when asked for (a small `Copy` view of the tree's data) as itself; a parent gives each child with its key, `each.node(key, child)`.
///
/// A look-up starts from any node (`Found::of(&root).find(path)`), takes one key per level, and hands back a `Found`: a small `Copy` value that dereferences to the caller's trait object and can itself be walked further, listed, visited and checked.
/// A `Found` holds what it was handed by value, so it borrows only the tree, not anything it passed through. `Tabled` owns a tree together with a table of its context-free levels.
///
/// The module gives no meaning to any key: it never splits, joins or orders them.
pub mod walk {

    // Join ----------------------------------------------------------------------------------------------------------------------------------------------

    /// A caller's trait is joined to this module by having `Node` as a supertrait, and by one `Set` written on a marker type. For a trait
    /// whose nodes give some of their children only in a context:
    /// ```
    /// use handrolled::walk::{Each, Found, Node, Set};
    ///
    /// trait Item<'t>: Node<'t,Kitchen> {}
    ///
    /// struct Order {reversed: bool}
    /// struct Kitchen;
    ///
    /// impl Set for Kitchen {
    ///
    ///     type Dyn<'t> = dyn Item<'t> + 't;
    ///     type Key<'t> = &'t str;
    ///     type Ctx = Order;
    ///
    ///     fn same(key: &str, probe: &str) -> bool {return key == probe;}
    ///
    /// }
    ///
    /// struct Shelf {cups: Vec<Cup>}
    /// struct Cup;
    ///
    /// impl<'t> Node<'t,Kitchen> for &'t Shelf {
    ///
    ///     fn nodes(&self, order: Option<&Order>, each: &mut Each<'_,'t,Kitchen>) {
    ///
    ///         each.node("first", &self.cups[0]);
    ///
    ///         if let Some(order) = order && !each.stopped() {each.node("end", &self.cups[if order.reversed {0} else {self.cups.len() - 1}]);}
    ///
    ///     }
    ///
    /// }
    ///
    /// impl<'t> Item<'t> for &'t Shelf {}
    ///
    /// impl Node<'_,Kitchen> for &Cup {}
    /// impl Item<'_> for &Cup {}
    ///
    /// let shelf = Shelf {cups: vec![Cup, Cup]};
    ///
    /// assert!(Found::<Kitchen>::of(&shelf).find(["first"]).is_ok());
    /// assert!(Found::<Kitchen>::of(&shelf).find_in(&Order {reversed: true}, ["end"]).is_ok());
    /// ```
    
    use super::*;
    use std::fmt::Debug;
    use std::marker::{PhantomData, Unsize};
    use std::ptr::NonNull;
    use held::Held;

    /// The most keys a path may have where a path is written down: `visit`, `check` and a `Tabled`. A look-up has no limit.
    pub const DEPTH: usize = 32;

    const ROOT: u32 = u32::MAX;

    type Trail<K> = Array<K,DEPTH>;

    /// What `walk` needs of every node: its children. The caller's own trait has it as a supertrait (`trait Item<'t>: Node<'t,Kitchen>`),
    /// so every node type implements it, and a node with no children implements it empty.
    pub trait Node<'t,W: Set + 't> {

        /// Gives its children to `each`: those it has whatever the context, then, given `ctx` and unless `each` has stopped, those only `ctx` shows.
        fn nodes(&self, _ctx: Option<&W::Ctx>, _each: &mut Each<'_,'t,W>) {}

        // fn move_to_adjacent_node() ? Is this a good idea?

    }

    pub trait Set: Sized {

        /// What a look-up hands back: the caller's trait object, for nodes that live or borrow for `'t`. Its trait has `Node` as a supertrait.
        type Dyn<'t>: ?Sized + Node<'t,Self> + 't where Self: 't;
        /// A key as it is lent for comparing: `&'t str` for names (whether a node holds a `String` or a `&'static str`), a number, any small value.
        /// A probe is the same type at any other lifetime.
        type Key<'t>: Copy + Debug;
        /// What a look-up may carry for nodes whose children depend on something outside the tree. `()` when nothing does.
        type Ctx: ?Sized;
        /// The room a found thing has for the node it holds: a node larger than this is refused when compiled. Words, so a node is aligned in
        /// it; a caller with larger nodes names more (`[usize; 16]`), at the cost of every found thing being that much larger.
        type Room: Copy = [usize; 8];

        /// Whether a child's key is the one asked for.
        fn same(key: Self::Key<'_>, probe: Self::Key<'_>) -> bool;

    }

    /// What a node gives its children to. During a look-up it keeps only the child whose key was asked for, and builds nothing for the others.
    pub struct Each<'e,'t,W: Set + 't> {mode: each::Mode<'e,'t,W>}

    /// A node that was reached: it dereferences to the caller's trait object, and can be walked on from.
    /// `'t` is the borrow of the tree; nothing else is borrowed, so it may be kept after its parents are gone.
    pub struct Found<'t,W: Set + 't> {held: Held<'t,W>}

    /// A path that led nowhere: `at` is the index of the first key that matched no child, `last` the node reached before it.
    pub struct Miss<'t,W: Set + 't> {pub at: usize, pub last: Found<'t,W>}

    /// A tree together with a table of every node that can be reached without a context, so those levels cost one hash each
    /// instead of a scan. It is the tree's owner: what a look-up returns borrows the `Tabled`, and `replace` swaps the tree and
    /// refills the table in the allocations it already has.
    pub struct Tabled<T,W: Set + 'static> {tree: NonNull<T>, root: for<'t> fn(&'t T) -> Found<'t,W>, rows: Vec<tabled::Row<'static,W>>, slots: Vec<u32>, owns: PhantomData<T>}

    mod found {

        use super::*;

        impl<'t,W: Set> Found<'t,W> {

            /// A node to start from or to give as a child: a reference to a node stored in the tree, or a small `Copy` view built on the
            /// spot, either being the caller's trait.
            #[inline(always)]
            pub fn of<H: Copy + Unsize<W::Dyn<'t>> + 't>(node: H) -> Self {return Self {held: Held::new(node)};}

            /// The node at the end of `path`, one key per level, through what needs no context. An empty path is this node itself.
            pub fn find<'p>(&self, path: impl IntoIterator<Item = W::Key<'p>>) -> Result<Self,Miss<'t,W>> where 't: 'p {return self.descend(path, None);}

            /// As `find`, also through what `ctx` shows.
            pub fn find_in<'p>(&self, ctx: &W::Ctx, path: impl IntoIterator<Item = W::Key<'p>>) -> Result<Self,Miss<'t,W>> where 't: 'p {return self.descend(path, Some(ctx));}

            /// Its children that need no context, each with its key, in the node's own order.
            pub fn children(&self, mut each: impl FnMut(W::Key<'t>, Self)) {

                self.list(None, &mut Each::tell(&mut |key, child| {each(key, child); return true;}));

            }

            /// As `children`, followed by those `ctx` shows.
            pub fn children_in(&self, ctx: &W::Ctx, mut each: impl FnMut(W::Key<'t>, Self)) {

                self.list(Some(ctx), &mut Each::tell(&mut |key, child| {each(key, child); return true;}));

            }

            /// Every node below this one that needs no context, with its path from here: depth first, a node before its children,
            /// siblings in the node's own order. Stops at the first failure of `each`, and fails on a path of more than `DEPTH` keys.
            pub fn visit(&self, mut each: impl FnMut(&[W::Key<'t>], Self) -> Attempt<()>) -> Attempt<()> {

                return self.below(None, &mut Trail::empty(), false, &mut each);

            }

            /// As `visit`, also through what `ctx` shows.
            pub fn visit_in(&self, ctx: &W::Ctx, mut each: impl FnMut(&[W::Key<'t>], Self) -> Attempt<()>) -> Attempt<()> {

                return self.below(Some(ctx), &mut Trail::empty(), false, &mut each);

            }

            /// Fails if, anywhere below this node among what needs no context, two siblings have the same key or a path has more than `DEPTH` keys.
            /// For when a tree is loaded: each node lists its children once per child.
            pub fn check(&self) -> Attempt<()> {return self.below(None, &mut Trail::empty(), true, &mut |_, _| Attempt::Ok(()));}

            /// As `check`, also through what `ctx` shows.
            pub fn check_in(&self, ctx: &W::Ctx) -> Attempt<()> {return self.below(Some(ctx), &mut Trail::empty(), true, &mut |_, _| Attempt::Ok(()));}

            pub(super) fn list(&self, ctx: Option<&W::Ctx>, each: &mut Each<'_,'t,W>) {Node::nodes(&**self, ctx, each);}

            pub(super) fn child<'p>(&self, probe: W::Key<'p>, ctx: Option<&W::Ctx>) -> Option<Self> where 't: 'p {

                let mut each = Each {mode: each::Mode::Seek {probe, hit: None}};

                self.list(ctx, &mut each);

                return match each.mode {each::Mode::Seek {hit, ..} => hit, _ => None};

            }

            fn descend<'p>(&self, path: impl IntoIterator<Item = W::Key<'p>>, ctx: Option<&W::Ctx>) -> Result<Self,Miss<'t,W>> where 't: 'p {

                let mut node = *self;

                for (at, probe) in path.into_iter().enumerate() {

                    match node.child(probe, ctx) {Some(next) => node = next, None => return Result::Err(Miss {at, last: node})}

                }

                return Result::Ok(node);

            }

            fn below(&self, ctx: Option<&W::Ctx>, trail: &mut Trail<W::Key<'t>>, strict: bool, each: &mut dyn FnMut(&[W::Key<'t>], Self) -> Attempt<()>) -> Attempt<()> {

                let mut fault = Attempt::Ok(());

                self.list(ctx, &mut Each::tell(&mut |key, child: Self| {

                    fault = 'enter: {

                        if trail.len() == DEPTH {break 'enter Err!("{:?} under {:?} is deeper than the {} levels this holds", key, trail.as_slice(), DEPTH);}

                        if strict {

                            let mut twins = Each {mode: each::Mode::Count {probe: key, hits: 0}};

                            self.list(ctx, &mut twins);

                            if let each::Mode::Count {hits: 2.., ..} = twins.mode {break 'enter Err!("{:?} is the key of more than one child of {:?}", key, trail.as_slice());}

                        }

                        trail.push(key);

                        let done = match each(trail.as_slice(), child) {Attempt::Ok(()) => child.below(ctx, &mut *trail, strict, &mut *each), failed => failed};

                        trail.pop();

                        done

                    };

                    return fault.is_ok();

                }));

                return fault;

            }

        }

        impl<'t,W: Set> std::ops::Deref for Found<'t,W> {type Target = W::Dyn<'t>; fn deref(&self) -> &W::Dyn<'t> {return self.held.get();}}

        impl<W: Set> Copy for Found<'_,W> {}
        impl<W: Set> Clone for Found<'_,W> {fn clone(&self) -> Self {return *self;}}

        impl<W: Set> Debug for Found<'_,W> {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "Found<{}>", std::any::type_name::<W>());}

        }

        impl<W: Set> Debug for Miss<'_,W> {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return f.debug_struct("Miss").field("at", &self.at).field("last", &self.last).finish();}

        }

    }

    mod held {

        use super::*;
        use std::mem::MaybeUninit;

        type Slot<W> = MaybeUninit<<W as Set>::Room>;

        /// A node kept by value in its set's `Room`, with the function that lends it back as the caller's trait object.
        pub struct Held<'t,W: Set + 't> {slot: Slot<W>, view: for<'a> unsafe fn(&'a Slot<W>) -> &'a W::Dyn<'t>, sent: PhantomData<*const W::Dyn<'t>>}

        impl<'t,W: Set> Held<'t,W> {

            #[inline(always)]
            pub fn new<H: Copy + Unsize<W::Dyn<'t>> + 't>(node: H) -> Self {

                const {assert!(size_of::<H>() <= size_of::<W::Room>() && align_of::<H>() <= align_of::<W::Room>(), "a node must fit in its set's `Room`: keep the rest in the tree and borrow it, or name a larger room")};

                let mut slot = Slot::<W>::uninit();

                // SAFETY: the assertion above is checked for every `H` this is compiled for, so `H` fits at the start of `slot` and is aligned there.
                unsafe {slot.as_mut_ptr().cast::<H>().write(node);}

                return Self {slot, view: Self::view::<H>, sent: PhantomData};

            }

            pub fn get(&self) -> &W::Dyn<'t> {

                // SAFETY: `slot` and `view` are set together in `new`, for one `H`, and are never changed.
                return unsafe {(self.view)(&self.slot)};

            }

            /// SAFETY: `slot` must have been written by `new::<H>` for this same `H`.
            unsafe fn view<'a,H: Copy + Unsize<W::Dyn<'t>> + 't>(slot: &'a Slot<W>) -> &'a W::Dyn<'t> {

                let node: *const W::Dyn<'t> = slot.as_ptr().cast::<H>();

                // SAFETY: `new::<H>` wrote an `H` at the start of `slot`, and `node` points at it as the trait object. `H` is `Copy`, so the bytes
                // stay a valid `H` wherever the `Held` is moved or copied to, and it is lent only for as long as `slot` is borrowed.
                return unsafe {&*node};

            }

        }

        // SAFETY: the slot holds an `H` by value, where `H` unsizes to `W::Dyn`; a trait object that says `Send + Sync` is only made from
        // types that are both, so the `H` may be sent and shared. `view` is a plain function, and `sent` only keeps these from being automatic.
        unsafe impl<'t,W: Set> Send for Held<'t,W> where W::Dyn<'t>: Send + Sync {}
        unsafe impl<'t,W: Set> Sync for Held<'t,W> where W::Dyn<'t>: Send + Sync {}

        impl<W: Set> Copy for Held<'_,W> {}
        impl<W: Set> Clone for Held<'_,W> {fn clone(&self) -> Self {return *self;}}

    }

    mod each {

        use super::*;

        pub enum Mode<'e,'t,W: Set + 't> {

            Seek {probe: W::Key<'e>, hit: Option<Found<'t,W>>},
            Count {probe: W::Key<'e>, hits: usize},
            Tell {sink: &'e mut dyn FnMut(W::Key<'t>, Found<'t,W>) -> bool, stop: bool},

        }

        impl<'e,'t,W: Set> Each<'e,'t,W> {

            /// Gives a child: a reference to a node stored in the tree, or a small `Copy` view built on the spot, either being the caller's trait.
            #[inline(always)]
            pub fn node<H: Copy + Unsize<W::Dyn<'t>> + 't>(&mut self, key: W::Key<'t>, node: H) {

                match &mut self.mode {

                    Mode::Seek {probe, hit} => if hit.is_none() && W::same(key, *probe) {*hit = Some(Found::of(node));},
                    Mode::Count {probe, hits} => if W::same(key, *probe) {*hits += 1;},
                    Mode::Tell {sink, stop} => if !*stop {*stop = !sink(key, Found::of(node));},

                }

            }

            /// Whether a child with this key would be used at all: ask before building one that is costly to build.
            pub fn wants(&self, key: W::Key<'t>) -> bool {

                return match &self.mode {

                    Mode::Seek {probe, hit} => hit.is_none() && W::same(key, *probe),
                    Mode::Count {probe, ..} => W::same(key, *probe),
                    Mode::Tell {stop, ..} => !*stop,

                };

            }

            /// Whether nothing more is wanted: a node with many children may stop giving.
            pub fn stopped(&self) -> bool {

                return match &self.mode {

                    Mode::Seek {hit, ..} => hit.is_some(),
                    Mode::Count {..} => false,
                    Mode::Tell {stop, ..} => *stop,

                };

            }

            pub(super) fn tell(sink: &'e mut dyn FnMut(W::Key<'t>, Found<'t,W>) -> bool) -> Self {
                
                return Self {mode: Mode::Tell {sink, stop: false}};
            
            }

        }

    }

    mod tabled {

        use super::*;

        pub struct Row<'t,W: Set + 't> {parent: u32, depth: u32, hash: u64, key: W::Key<'t>, node: Found<'t,W>}

        impl<T,W: Set + 'static> Tabled<T,W> {

            pub fn tree(&self) -> &T {return self.lent().0;}

            /// How many nodes are tabled.
            pub fn len(&self) -> usize {return self.rows.len();}

            pub fn capacity(&self) -> usize {return self.rows.capacity();}

            fn lent<'a>(&'a self) -> (&'a T, &'a [Row<'a,W>]) {

                let rows: *const [Row<'static,W>] = self.rows.as_slice();

                // SAFETY: `self.tree` came from a `Box` in `new`, holds a live `T`, and is written only by `replace` and `drop`, which have
                // `&mut self`. `Row<'static,W>` and `Row<'a,W>` are one type but for the lifetime, so one layout. Every row was built by `fill`
                // from this very tree, through `root` and `Node::nodes`, all of which are written for any lifetime and so can have put
                // into a row only what borrows the tree (or lives forever); the tree stays where it is, shared and unreplaced, for `'a`.
                return unsafe {(self.tree.as_ref(), &*(rows as *const [Row<'a,W>]))};

            }

        }

        impl<T,W: Set + 'static> Tabled<T,W> where for<'a> W::Key<'a>: Hashable {

            /// Takes the tree and tables it; `root` says where it starts: `fn whole(room: &Room) -> Found<'_,Kitchen> {return Found::of(room);}`.
            /// Fails, dropping the tree, on what `Found::check` fails on.
            pub fn new(tree: T, root: for<'t> fn(&'t T) -> Found<'t,W>) -> Attempt<Self> {

                let mut tabled = Self {tree: NonNull::from(Box::leak(Box::new(tree))), root, rows: Vec::new(), slots: Vec::new(), owns: PhantomData};

                tabled.fill()?;

                return Attempt::Ok(tabled);

            }

            /// Drops the tree, puts `tree` in its place and tables it, allocating only if it has more nodes than any before it.
            /// On a failure the new tree is in place with an empty table: every look-up still answers, by the ordinary descent.
            pub fn replace(&mut self, tree: T) -> Attempt<()> {

                self.rows.clear();

                // SAFETY: `self.tree` came from a `Box` in `new` and holds a live `T`. Nothing borrows the old tree: the rows are cleared,
                // and every `&T` and `Found` this lent borrowed `self`, which is borrowed mutably here.
                drop(unsafe {self.tree.as_ptr().replace(tree)});

                return self.fill();

            }

            /// The node at the end of `path`, as `Found::find` from the root.
            pub fn find<'a,'p>(&'a self, path: impl IntoIterator<Item = W::Key<'p>>) -> Result<Found<'a,W>,Miss<'a,W>> where 'a: 'p {return self.descend(path, None);}

            /// As `find`, going on below the tabled levels through what `ctx` shows.
            pub fn find_in<'a,'p>(&'a self, ctx: &W::Ctx, path: impl IntoIterator<Item = W::Key<'p>>) -> Result<Found<'a,W>,Miss<'a,W>> where 'a: 'p {return self.descend(path, Some(ctx));}

            fn descend<'a,'p>(&'a self, path: impl IntoIterator<Item = W::Key<'p>>, ctx: Option<&W::Ctx>) -> Result<Found<'a,W>,Miss<'a,W>> where W::Key<'p>: Hashable, 'a: 'p {

                let (tree, rows) = self.lent();
                let mut path = path.into_iter().enumerate();
                let mut node = (self.root)(tree);
                let mut row = ROOT;

                while let Some((at, probe)) = path.next() {

                    if let Some(next) = find::<W>(rows, &self.slots, row, (row, probe).hash_key(), probe) {

                        (row, node) = (next, rows[next as usize].node);

                        continue;

                    }

                    // The table ends here, or there is no such child: the scan decides which, and what a context shows is only ever found by it.
                    match node.child(probe, ctx) {Some(next) => node = next, None => return Result::Err(Miss {at, last: node})}

                    break;

                }

                for (at, probe) in path {

                    match node.child(probe, ctx) {Some(next) => node = next, None => return Result::Err(Miss {at, last: node})}

                }

                return Result::Ok(node);

            }

            fn fill(&mut self) -> Attempt<()> {

                self.rows.clear();
                self.slots.fill(0);

                // SAFETY: as in `lent`; this borrow ends with the call.
                let tree: &T = unsafe {self.tree.as_ref()};

                // SAFETY: one type but for the lifetime, so one layout, and the vector is empty: nothing of an earlier tree is in it to
                // be read, and `Row` has no destructor that `clear` could have run on one. What is pushed borrows `tree`, and is read
                // again only through `lent`.
                let rows: &mut Vec<Row<'_,W>> = unsafe {&mut *(&raw mut self.rows).cast()};

                let slots = &mut self.slots;

                let (mut parent, mut depth, mut node, mut next) = (ROOT, 0, (self.root)(tree), 0);

                // Breadth first: the rows are their own work list.
                let done = loop {

                    let mut fault = Attempt::Ok(());

                    node.list(None, &mut Each::tell(&mut |key, child| {

                        fault = 'add: {

                            let depth = depth + 1;

                            if depth as usize > DEPTH {break 'add Err!("{:?} under {:?} is deeper than the {} levels this holds", key, path::<W>(rows, parent).as_slice(), DEPTH);}

                            if rows.len() == ROOT as usize {break 'add Err!("{:?} under {:?} is one node more than the {} this holds", key, path::<W>(rows, parent).as_slice(), ROOT);}

                            let hash = (parent, key).hash_key();

                            if find::<W>(rows, slots, parent, hash, key).is_some() {break 'add Err!("{:?} is the key of more than one child of {:?}", key, path::<W>(rows, parent).as_slice());}

                            rows.push(Row {parent, depth, hash, key, node: child});

                            if rows.len() * 2 <= slots.len() {seat(slots, hash, rows.len() as u32); break 'add Attempt::Ok(());}

                            // Slots are kept at most half full, so a scan for a free slot always ends.
                            slots.clear();
                            slots.resize((rows.len() * 2).next_power_of_two().max(16), 0);

                            for (at, row) in rows.iter().enumerate() {seat(slots, row.hash, at as u32 + 1);}

                            Attempt::Ok(())

                        };

                        return fault.is_ok();

                    }));

                    if fault.is_err() {break fault;}

                    if next == rows.len() {break Attempt::Ok(());}

                    (parent, depth, node) = (next as u32, rows[next].depth, rows[next].node);
                    next += 1;

                };

                if done.is_err() {self.rows.clear(); self.slots.fill(0);}

                return done;

            }

        }

        /// `row` is the row's index plus one; zero is an empty slot.
        fn seat(slots: &mut [u32], hash: u64, row: u32) {

            let mask = slots.len() - 1;
            let mut at = (hash >> 32) as usize & mask;

            while slots[at] != 0 {at = (at + 1) & mask;}

            slots[at] = row;

        }

        fn path<'a,W: Set>(rows: &[Row<'a,W>], mut at: u32) -> Trail<W::Key<'a>> {

            let mut trail = Trail::empty();

            while at != ROOT {trail.push(rows[at as usize].key); at = rows[at as usize].parent;}

            trail.as_mut_slice().reverse();

            return trail;

        }

        fn find<W: Set>(rows: &[Row<'_,W>], slots: &[u32], parent: u32, hash: u64, probe: W::Key<'_>) -> Option<u32> {

            if slots.is_empty() {return None;}

            let mask = slots.len() - 1;
            let mut at = (hash >> 32) as usize & mask;

            loop {

                let row = slots[at].checked_sub(1)?;
                let held = &rows[row as usize];

                if held.hash == hash && held.parent == parent && W::same(held.key, probe) {return Some(row);}

                at = (at + 1) & mask;

            }

        }

        impl<T,W: Set + 'static> Drop for Tabled<T,W> {

            // SAFETY: `self.tree` came from a `Box` in `new` and is freed only here. The rows that point into it are never read again.
            fn drop(&mut self) {drop(unsafe {Box::from_raw(self.tree.as_ptr())});}

        }

        // SAFETY: it owns a `T` and lends `&T`, like a `Box<T>` that also holds references into itself (the rows), so it is sent with
        // references to `T` inside it: `T` must be `Sync` as well as `Send`. The rows are `Found`s and keys, whose own rules the bound keeps.
        unsafe impl<T: Send + Sync,W: Set + 'static> Send for Tabled<T,W> where Row<'static,W>: Send {}
        unsafe impl<T: Sync,W: Set + 'static> Sync for Tabled<T,W> where Row<'static,W>: Sync {}

    }

    #[cfg(test)]
    mod tests {

        use super::*;
        use std::any::Any;
        use std::sync::atomic::{AtomicU32, Ordering};

        // The plainest use: one trait with a children function -----------------------------------------------------------------------------------------

        trait Thing<'t>: Node<'t,Things> {

            fn name(&self) -> String;

        }

        struct Things;

        impl Set for Things {

            type Dyn<'t> = dyn Thing<'t> + 't;
            type Key<'t> = &'t str;
            type Ctx = ();

            fn same(key: &str, probe: &str) -> bool {return key == probe;}

        }

        struct Plant {stem: Stem}
        struct Stem {buds: Vec<String>}

        #[derive(Clone,Copy)]
        struct Bud<'t> {stem: &'t Stem, at: usize}
        #[derive(Clone,Copy)]
        struct Petal<'t> {bud: Bud<'t>}

        impl<'t> Thing<'t> for &'t Plant {

            fn name(&self) -> String {return "plant".to_string();}

        }

        impl<'t> Node<'t,Things> for &'t Plant {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Things>) {each.node("stem", &self.stem);}

        }

        impl<'t> Thing<'t> for &'t Stem {

            fn name(&self) -> String {return "stem".to_string();}

        }

        impl<'t> Node<'t,Things> for &'t Stem {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Things>) {

                let stem: &'t Stem = self;

                for (at, name) in stem.buds.iter().enumerate() {each.node(name.as_str(), Bud {stem, at});}

            }

        }

        impl<'t> Thing<'t> for Bud<'t> {

            fn name(&self) -> String {return format!("bud {}", self.stem.buds[self.at]);}

        }

        impl<'t> Node<'t,Things> for Bud<'t> {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Things>) {each.node("petal", Petal {bud: *self});}

        }

        impl<'t> Thing<'t> for Petal<'t> {fn name(&self) -> String {return format!("petal of {}", self.bud.name());}}

        impl<'t> Node<'t,Things> for Petal<'t> {}

        #[test]
        fn one_trait_reaches_stored_and_made_nodes_and_what_is_found_outlives_the_walk() {

            let plant = Plant {stem: Stem {buds: vec!["a".to_string(), "b".to_string()]}};

            let petal = {

                let root = Found::<Things>::of(&plant);

                root.find(["stem", "b", "petal"]).unwrap()

            };

            assert_eq!(petal.name(), "petal of bud b");

        }

        // A kitchen: text keys, a context, stored and made nodes --------------------------------------------------------------------------------------

        /// The caller's own shared functions; how a node gives its children is `Node`, which this builds on.
        trait Item<'t>: Node<'t,Kitchen> + Send + Sync {

            fn label(&self) -> String;

            fn weight(&self) -> u32 {return 0;}

            /// An owned answer, for use after the tree has been let go.
            fn weigh(&self) -> Weighed {return Weighed {label: self.label(), weight: self.weight()};}

            fn exact(&self) -> Option<&dyn Any> {return None;}

        }

        #[derive(Debug,PartialEq)]
        struct Weighed {label: String, weight: u32}

        struct Kitchen;

        impl Set for Kitchen {

            type Dyn<'t> = dyn Item<'t> + 't;
            type Key<'t> = &'t str;
            type Ctx = Order;

            fn same(key: &str, probe: &str) -> bool {return key == probe;}

        }

        /// Which way round the places of a row are counted: nothing in the tree says.
        struct Order {reversed: bool}

        /// What a room stores: boxes of mixed types, with functions of their own.
        trait Fixture: Send + Sync {

            fn name(&self) -> &str;

            fn label(&self) -> String;

            fn children<'t>(&'t self, _each: &mut Each<'_,'t,Kitchen>) {}

        }

        struct Room {fixtures: Vec<Box<dyn Fixture>>, seal: Arc<()>}
        struct Shelf {name: String, cups: Vec<Cup>, rack: Rack}
        struct Drawer {name: String}
        struct Cup {name: &'static str, grams: u32, sips: AtomicU32}
        struct Rack {names: Vec<String>, rows: Vec<Vec<u32>>}

        #[derive(Clone,Copy)]
        struct Line<'t> {rack: &'t Rack, row: usize}
        #[derive(Clone,Copy)]
        struct Place<'t> {rack: &'t Rack, row: usize, at: usize}

        const PLACES: [&str; 3] = ["first", "second", "third"];

        impl Cup {

            fn new(name: &'static str, grams: u32) -> Self {return Self {name, grams, sips: AtomicU32::new(0)};}

            /// A function of its own, outside the shared set.
            fn sip(&self) -> u32 {return self.sips.fetch_add(1, Ordering::Relaxed) + 1;}

        }

        /// A stored fixture of any type is the caller's trait through its own functions.
        impl<'t> Item<'t> for &'t dyn Fixture {

            fn label(&self) -> String {return (**self).label();}

        }

        impl<'t> Node<'t,Kitchen> for &'t dyn Fixture {

            fn nodes(&self, _: Option<&Order>, each: &mut Each<'_,'t,Kitchen>) {let fixture: &'t dyn Fixture = *self; fixture.children(each);}

        }

        impl<'t> Item<'t> for &'t Room {

            fn label(&self) -> String {return "room".to_string();}

        }

        impl<'t> Node<'t,Kitchen> for &'t Room {

            fn nodes(&self, _: Option<&Order>, each: &mut Each<'_,'t,Kitchen>) {

                for fixture in &self.fixtures {let fixture: &'t dyn Fixture = &**fixture; each.node(fixture.name(), fixture);}

            }

        }

        impl Fixture for Shelf {

            fn name(&self) -> &str {return &self.name;}

            fn label(&self) -> String {return format!("shelf {}", self.name);}

            fn children<'t>(&'t self, each: &mut Each<'_,'t,Kitchen>) {

                for cup in &self.cups {each.node(cup.name, cup);}

                each.node("rack", &self.rack);

            }

        }

        impl Fixture for Drawer {

            fn name(&self) -> &str {return &self.name;}

            fn label(&self) -> String {return format!("drawer {}", self.name);}

        }

        impl<'t> Item<'t> for &'t Cup {

            fn label(&self) -> String {return format!("cup {}", self.name);}

            fn weight(&self) -> u32 {return self.grams;}

            fn exact(&self) -> Option<&dyn Any> {return Some(*self);}

        }

        impl<'t> Node<'t,Kitchen> for &'t Cup {}

        /// A stored node whose children are made, each borrowing its key from the rack.
        impl<'t> Item<'t> for &'t Rack {

            fn label(&self) -> String {return "rack".to_string();}

        }

        impl<'t> Node<'t,Kitchen> for &'t Rack {

            fn nodes(&self, _: Option<&Order>, each: &mut Each<'_,'t,Kitchen>) {

                let rack: &'t Rack = self;

                for (row, name) in rack.names.iter().enumerate() {each.node(name.as_str(), Line {rack, row});}

            }

        }

        /// A made node whose children are made, and which the context decides.
        impl<'t> Item<'t> for Line<'t> {

            fn label(&self) -> String {return format!("line {}", self.rack.names[self.row]);}

            fn weight(&self) -> u32 {return self.rack.rows[self.row].iter().sum();}

        }

        impl<'t> Node<'t,Kitchen> for Line<'t> {

            fn nodes(&self, order: Option<&Order>, each: &mut Each<'_,'t,Kitchen>) {

                let Some(order) = order else {return;};

                let count = self.rack.rows[self.row].len();

                for place in 0..count {

                    let at = if order.reversed {count - 1 - place} else {place};

                    each.node(PLACES[place], Place {rack: self.rack, row: self.row, at});

                }

            }

        }

        impl<'t> Item<'t> for Place<'t> {

            fn label(&self) -> String {return format!("place {} of {}", self.at, self.rack.names[self.row]);}

            fn weight(&self) -> u32 {return self.rack.rows[self.row][self.at];}

        }

        impl<'t> Node<'t,Kitchen> for Place<'t> {}

        fn shelf(name: &str, cups: Vec<Cup>, names: &[&str], rows: Vec<Vec<u32>>) -> Box<dyn Fixture> {

            return Box::new(Shelf {name: name.to_string(), cups, rack: Rack {names: names.iter().map(|name| name.to_string()).collect(), rows}});

        }

        fn room() -> Room {

            return Room {seal: Arc::new(()), fixtures: vec![

                shelf("top shelf", vec![Cup::new("mug", 300), Cup::new("tea.cup", 150)], &["front", "back"], vec![vec![1, 2, 3], vec![40, 50]]),
                shelf("low shelf", vec![Cup::new("mug", 310)], &[], vec![]),
                Box::new(Drawer {name: "drawer".to_string()}) as Box<dyn Fixture>,

            ]};

        }

        fn whole(room: &Room) -> Found<'_,Kitchen> {return Found::of(room);}

        const FORWARD: Order = Order {reversed: false};
        const BACKWARD: Order = Order {reversed: true};

        fn message<T>(attempt: Attempt<T>) -> String {

            return match attempt {Attempt::Err(fail) => fail.msg().to_string(), Attempt::Ok(_) => panic!("this should have failed")};

        }

        #[test]
        fn a_path_takes_one_key_per_level_and_an_empty_path_is_the_root() {

            let room = room();
            let root = whole(&room);

            assert_eq!(root.find(["top shelf"]).ok().unwrap().label(), "shelf top shelf");
            assert_eq!(root.find(["top shelf", "tea.cup"]).ok().unwrap().label(), "cup tea.cup");
            assert_eq!(root.find(["drawer"]).ok().unwrap().label(), "drawer drawer", "a sibling of another type");
            assert_eq!(root.find([]).ok().unwrap().label(), "room", "an empty path is the node itself");

            assert!(root.find(["mug"]).is_err(), "a key two levels down does not match one level down");
            assert!(root.find(["rack"]).is_err());

            // The same key under two parents is two nodes.
            assert_eq!(root.find(["top shelf", "mug"]).ok().unwrap().weight(), 300);
            assert_eq!(root.find(["low shelf", "mug"]).ok().unwrap().weight(), 310);

            // A found node is walked on from like a root.
            let top = root.find(["top shelf"]).ok().unwrap();

            assert_eq!(top.find(["rack", "back"]).ok().unwrap().weight(), 90);

        }

        #[test]
        fn a_miss_says_which_key_matched_nothing_and_where_it_had_got_to() {

            let room = room();
            let root = whole(&room);

            let Result::Err(miss) = root.find(["attic", "mug"]) else {panic!("there is no attic")};
            assert_eq!((miss.at, miss.last.label()), (0, "room".to_string()), "no such fixture");

            let Result::Err(miss) = root.find(["top shelf", "jug"]) else {panic!("there is no jug")};
            assert_eq!((miss.at, miss.last.label()), (1, "shelf top shelf".to_string()), "the shelf has no such cup");

            let Result::Err(miss) = root.find_in(&FORWARD, ["top shelf", "rack", "back", "third"]) else {panic!("the back line has two places")};
            assert_eq!((miss.at, miss.last.label()), (3, "line back".to_string()), "not shown in this order");

            let Result::Err(miss) = root.find(["drawer", "mug", "handle"]) else {panic!("a drawer holds nothing")};
            assert_eq!(miss.at, 1, "the first key that failed, not the last");

            // Both print without asking anything of the caller's trait, so a look-up can be unwrapped.
            let said = format!("{miss:?}");
            assert!(said.contains("at: 1") && said.contains("Kitchen"), "{said}");
            assert_eq!(root.find(["drawer"]).unwrap().label(), "drawer drawer");

        }

        #[test]
        fn one_path_crosses_from_stored_nodes_into_two_made_levels() {

            let room = room();
            let root = whole(&room);

            let line = root.find(["top shelf", "rack", "front"]).ok().unwrap();
            assert_eq!((line.label(), line.weight()), ("line front".to_string(), 6), "a made node under three stored ones");

            let place = root.find_in(&FORWARD, ["top shelf", "rack", "front", "second"]).ok().unwrap();
            assert_eq!((place.label(), place.weight()), ("place 1 of front".to_string(), 2), "a made node under a made node");

            // Walking on from the made node gives the same thing as the whole path.
            assert_eq!(line.find_in(&FORWARD, ["second"]).ok().unwrap().weigh(), place.weigh());

        }

        #[test]
        fn the_context_decides_which_child_a_key_reaches() {

            let room = room();
            let root = whole(&room);
            let path = ["top shelf", "rack", "back", "first"];

            assert_eq!(root.find_in(&FORWARD, path).ok().unwrap().weight(), 40);
            assert_eq!(root.find_in(&BACKWARD, path).ok().unwrap().weight(), 50);

            let Result::Err(miss) = root.find(path) else {panic!("places need an order")};
            assert_eq!(miss.at, 3, "without a context only what needs none is there");

        }

        #[test]
        fn what_is_found_is_the_callers_own_trait_and_can_be_taken_to_its_own_type() {

            let room = room();
            let found = whole(&room).find(["top shelf", "mug"]).ok().unwrap();

            let item: &dyn Item = &*found;
            assert_eq!((item.label(), found.weight()), ("cup mug".to_string(), 300));

            let cup: &Cup = found.exact().and_then(|any| any.downcast_ref()).expect("a cup says what it is");
            assert_eq!((cup.sip(), cup.sip()), (1, 2), "a function of its own, on state inside the tree");

            assert!(whole(&room).find(["top shelf"]).ok().unwrap().exact().is_none());

        }

        #[test]
        fn a_made_node_is_used_after_its_parents_and_the_tree_are_gone() {

            let room = room();

            let place = {

                let rack = whole(&room).find(["top shelf", "rack"]).ok().unwrap();
                let line = rack.find(["back"]).ok().unwrap();

                line.find_in(&BACKWARD, ["second"]).ok().unwrap()

            };

            assert_eq!(place.weight(), 40, "the line that made it and the rack before that are gone");

            // Behind a lock: an owned answer from one of the caller's own functions lets the guard go before it is used.
            let shared = RwLock::new(room);

            let weighed = {

                let guard = shared.read().unwrap();

                whole(&guard).find_in(&FORWARD, ["top shelf", "rack", "front", "third"]).ok().unwrap().weigh()

            };

            *shared.write().unwrap() = Room {fixtures: Vec::new(), seal: Arc::new(())};

            assert_eq!(weighed, Weighed {label: "place 2 of front".to_string(), weight: 3});

        }

        #[test]
        fn children_are_listed_in_the_nodes_own_order() {

            let room = room();
            let root = whole(&room);

            let mut names = Vec::new();
            root.children(|key, child| names.push(format!("{key}={}", child.label())));
            assert_eq!(names, ["top shelf=shelf top shelf", "low shelf=shelf low shelf", "drawer=drawer drawer"]);

            let line = root.find(["top shelf", "rack", "front"]).ok().unwrap();

            let mut bare = Vec::new();
            line.children(|key, _| bare.push(key));
            assert!(bare.is_empty(), "a line's places need a context");

            let mut weights = Vec::new();
            line.children_in(&BACKWARD, |key, child| weights.push((key, child.weight())));
            assert_eq!(weights, [("first", 3), ("second", 2), ("third", 1)]);

            let mut count = 0;
            root.find(["drawer"]).ok().unwrap().children(|_, _| count += 1);
            assert_eq!(count, 0);

        }

        #[test]
        fn every_node_is_visited_depth_first_with_its_path() {

            let room = room();
            let root = whole(&room);

            let mut seen = Vec::new();
            let done = root.visit(|path, _| {seen.push(path.join("/")); return Attempt::Ok(());});

            assert!(done.is_ok());
            assert_eq!(seen, [

                "top shelf", "top shelf/mug", "top shelf/tea.cup", "top shelf/rack", "top shelf/rack/front", "top shelf/rack/back",
                "low shelf", "low shelf/mug", "low shelf/rack", "drawer",

            ]);

            let mut places = Vec::new();
            let done = root.visit_in(&FORWARD, |path, node| {if path.len() == 4 {places.push((path[2], path[3], node.weight()));} return Attempt::Ok(());});

            assert!(done.is_ok());
            assert_eq!(places, [("front", "first", 1), ("front", "second", 2), ("front", "third", 3), ("back", "first", 40), ("back", "second", 50)]);

            // A failure of the visitor ends the visit and comes back.
            let mut count = 0;
            let stopped = root.visit(|path, _| {count += 1; return if path.len() == 2 {Err!("stopped at {:?}", path)} else {Attempt::Ok(())};});

            assert!(message(stopped).contains("mug"));
            assert_eq!(count, 2);

        }

        #[test]
        fn a_load_check_names_two_siblings_with_one_key() {

            let mut room = room();

            assert!(whole(&room).check().is_ok() && whole(&room).check_in(&FORWARD).is_ok());

            room.fixtures.push(shelf("spare", vec![Cup::new("mug", 1), Cup::new("jug", 2), Cup::new("mug", 3)], &[], vec![]));

            let said = message(whole(&room).check());
            assert!(said.contains("\"mug\"") && said.contains("\"spare\""), "the key and its parent's path: {said}");

            // The same key under two different parents is not a fault; two lines of one name are, though they are made.
            let mut room = self::room();
            room.fixtures.push(shelf("spare", vec![], &["left", "left"], vec![vec![1], vec![2]]));

            let said = message(whole(&room).check());
            assert!(said.contains("\"left\"") && said.contains("\"rack\""), "{said}");

        }

        // Numbers: integer keys, no context, nearly everything made -----------------------------------------------------------------------------------

        trait Value<'t>: Node<'t,Sums> {

            fn get(&self) -> u32;

        }

        struct Sums;

        impl Set for Sums {

            type Dyn<'t> = dyn Value<'t> + 't;
            type Key<'t> = u32;
            type Ctx = ();

            fn same(key: u32, probe: u32) -> bool {return key == probe;}

        }

        struct Grid {width: u32, cells: Vec<u32>}
        struct Nest(Option<Box<Nest>>);

        #[derive(Clone,Copy)]
        struct Across<'t> {grid: &'t Grid, y: u32}
        #[derive(Clone,Copy)]
        struct Cell<'t> {grid: &'t Grid, at: usize}

        impl<'t> Value<'t> for &'t Grid {

            fn get(&self) -> u32 {return self.cells.iter().sum();}

        }

        impl<'t> Node<'t,Sums> for &'t Grid {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Sums>) {

                let grid: &'t Grid = self;

                for y in 0..grid.cells.len() as u32 / grid.width {each.node(y, Across {grid, y});}

            }

        }

        impl<'t> Value<'t> for Across<'t> {

            fn get(&self) -> u32 {return self.grid.cells.iter().skip((self.y * self.grid.width) as usize).take(self.grid.width as usize).sum();}

        }

        impl<'t> Node<'t,Sums> for Across<'t> {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Sums>) {

                for x in 0..self.grid.width {

                    // A key computed on the spot: nothing holds it.
                    if each.wants(x) {each.node(x, Cell {grid: self.grid, at: (self.y * self.grid.width + x) as usize});}

                }

            }

        }

        impl<'t> Value<'t> for Cell<'t> {fn get(&self) -> u32 {return self.grid.cells[self.at];}}

        impl<'t> Node<'t,Sums> for Cell<'t> {}

        impl<'t> Value<'t> for &'t Nest {

            fn get(&self) -> u32 {return 0;}

        }

        impl<'t> Node<'t,Sums> for &'t Nest {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Sums>) {let nest: &'t Nest = self; if let Some(inner) = &nest.0 {each.node(0, &**inner);}}

        }

        fn chain(nest: &Nest) -> Found<'_,Sums> {return Found::of(nest);}

        fn nest(levels: usize) -> Nest {

            let mut nest = Nest(None);

            for _ in 0..levels {nest = Nest(Some(Box::new(nest)));}

            return nest;

        }

        #[test]
        fn integer_keys_reach_made_nodes_without_any_context_argument() {

            let grid = Grid {width: 3, cells: vec![1, 2, 3, 10, 20, 30]};
            let root = Found::<Sums>::of(&grid);

            assert_eq!(root.get(), 66);
            assert_eq!(root.find([1]).ok().unwrap().get(), 60);
            assert_eq!(root.find([1, 2]).ok().unwrap().get(), 30);
            assert_eq!(root.find(vec![0u32, 1]).ok().unwrap().get(), 2, "a path built at run time");

            let Result::Err(miss) = root.find([1, 3]) else {panic!("a line has three cells")};
            assert_eq!((miss.at, miss.last.get()), (1, 60));

            let mut seen = Vec::new();
            let done = root.visit(|path, node| {seen.push((path.to_vec(), node.get())); return Attempt::Ok(());});

            assert!(done.is_ok());
            assert_eq!(seen.len(), 8);
            assert_eq!(seen[1], (vec![0, 0], 1));
            assert_eq!(seen[7], (vec![1, 2], 30));

        }

        #[test]
        fn a_load_check_names_a_path_that_is_too_deep() {

            let fits = nest(DEPTH);

            assert!(Found::<Sums>::of(&fits).check().is_ok(), "{DEPTH} keys is the most a path may have");

            let deep = nest(DEPTH + 1);
            let said = message(Found::<Sums>::of(&deep).check());

            assert!(said.contains("deeper") && said.contains(&DEPTH.to_string()), "{said}");
            assert!(message(Found::<Sums>::of(&deep).visit(|_, _| Attempt::Ok(()))).contains("deeper"), "a visit cannot write the path down either");

            // A look-up writes no path down, so it has no limit.
            assert!(Found::<Sums>::of(&deep).find(std::iter::repeat_n(0, DEPTH + 1)).is_ok());

        }

        // A document: the second use ------------------------------------------------------------------------------------------------------------------

        trait Json<'t>: Node<'t,Doc> {

            fn show(&self) -> String;

            fn number(&self) -> Option<f64> {return None;}

        }

        /// A key that is a field's name or a position in a list: any small value that can be compared will do.
        #[derive(Clone,Copy,Debug,PartialEq)]
        enum Step<'a> {Name(&'a str), Index(usize)}

        struct Doc;

        // A caller's trait whose stored nodes are boxed behind another trait of its own, keys the parents take from the children as they give
        // them, and a walk begun from a node held only as that trait object.

        trait Titled<'t>: Node<'t,Library> {

            fn title(&self) -> String;

        }

        struct Library;

        impl Set for Library {

            type Dyn<'t> = dyn Titled<'t> + 't;
            type Key<'t> = &'t str;
            type Ctx = ();

            fn same(key: &str, probe: &str) -> bool {return key == probe;}

        }

        struct Stack(Vec<Box<dyn Volume>>);
        struct Book {name: String, leaves: Vec<Leaf>}
        struct Leaf {name: String}

        /// What the stack holds: anything with a name and a title that gives its children.
        trait Volume {

            fn name(&self) -> &str;

            fn title(&self) -> String;

            fn children<'t>(&'t self, _each: &mut Each<'_,'t,Library>) {}

        }

        impl Volume for Book {

            fn name(&self) -> &str {return &self.name;}

            fn title(&self) -> String {return format!("the book {}", self.name);}

            fn children<'t>(&'t self, into: &mut Each<'_,'t,Library>) {for leaf in &self.leaves {into.node(leaf.name.as_str(), leaf);}}

        }

        impl<'t> Titled<'t> for &'t dyn Volume {

            fn title(&self) -> String {return (**self).title();}

        }

        impl<'t> Node<'t,Library> for &'t dyn Volume {

            fn nodes(&self, _: Option<&()>, into: &mut Each<'_,'t,Library>) {let volume: &'t dyn Volume = *self; volume.children(into);}

        }

        impl<'t> Titled<'t> for &'t Stack {

            fn title(&self) -> String {return "the stack".to_string();}

        }

        impl<'t> Node<'t,Library> for &'t Stack {

            fn nodes(&self, _: Option<&()>, into: &mut Each<'_,'t,Library>) {

                for volume in &self.0 {let volume: &'t dyn Volume = &**volume; into.node(volume.name(), volume);}

            }

        }

        impl<'t> Titled<'t> for &'t Leaf {fn title(&self) -> String {return format!("leaf {}", self.name);}}

        impl<'t> Node<'t,Library> for &'t Leaf {}

        #[test]
        fn a_parent_takes_each_childs_key_from_the_child_and_a_walk_starts_from_any_node() {

            let book = |name: &str, leaves: &[&str]| Box::new(Book {name: name.to_string(), leaves: leaves.iter().map(|leaf| Leaf {name: leaf.to_string()}).collect()}) as Box<dyn Volume>;
            let stack = Stack(vec![book("a", &["1", "2"]), book("b c", &["1", "p.2"])]);
            let root = Found::<Library>::of(&stack);

            // keys the nodes hold as `String`s, and a path cut from a short-lived one
            let typed = String::from("b c/p.2");

            assert_eq!(root.find(typed.split('/')).ok().map(|leaf| leaf.title()), Some("leaf p.2".to_string()));
            assert_eq!(root.find(["a"]).ok().map(|book| book.title()), Some("the book a".to_string()));
            assert_eq!(root.find(["a", "3"]).err().map(|miss| (miss.at, miss.last.title())), Some((1, "the book a".to_string())));

            // and from a node held only as the caller's trait object
            let alone: Box<dyn Volume> = Box::new(Book {name: "d".to_string(), leaves: vec![Leaf {name: "9".to_string()}]});
            let alone: &dyn Volume = &*alone;

            assert_eq!(Found::<Library>::of(alone).find(["9"]).ok().map(|leaf| leaf.title()), Some("leaf 9".to_string()));
            assert_eq!(Found::<Library>::of(alone).title(), "the book d");

        }

        // A set that names a larger room, for made nodes too large for the usual one.

        trait Wide<'t>: Node<'t,Big> {

            fn sum(&self) -> u64;

        }

        struct Big;

        impl Set for Big {

            type Dyn<'t> = dyn Wide<'t> + 't;
            type Key<'t> = u32;
            type Ctx = ();
            type Room = [usize; 16];

            fn same(key: u32, probe: u32) -> bool {return key == probe;}

        }

        struct Ledger(Vec<[u64; 12]>);

        /// Thirteen words: a line copied out of the ledger, and the ledger.
        #[derive(Clone, Copy)]
        struct Line13<'t> {ledger: &'t Ledger, line: [u64; 12]}

        impl<'t> Wide<'t> for &'t Ledger {

            fn sum(&self) -> u64 {return 0;}

        }

        impl<'t> Node<'t,Big> for &'t Ledger {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Big>) {

                let ledger: &'t Ledger = self;

                for (at, line) in ledger.0.iter().enumerate() {each.node(at as u32, Line13 {ledger, line: *line});}

            }

        }

        impl<'t> Wide<'t> for Line13<'t> {fn sum(&self) -> u64 {return self.line.iter().sum::<u64>() + self.ledger.0.len() as u64;}}

        impl<'t> Node<'t,Big> for Line13<'t> {}

        #[test]
        fn a_set_may_name_a_larger_room_for_its_made_nodes() {

            let ledger = Ledger(vec![[1; 12], [2; 12]]);
            let root: Found<'_,Big> = Found::of(&ledger);

            assert_eq!(root.find([1u32]).ok().map(|line| line.sum()), Some(26));
            assert!(root.find([2u32]).is_err());

            // the room is what a found thing is made larger by: sixteen words here, eight where a set names none, and one for reading it
            assert_eq!((size_of::<Found<'_,Big>>(), size_of::<Found<'_,Sums>>()), (17 * size_of::<usize>(), 9 * size_of::<usize>()));

        }

        impl Set for Doc {

            type Dyn<'t> = dyn Json<'t> + 't;
            type Key<'t> = Step<'t>;
            type Ctx = ();

            fn same(key: Step<'_>, probe: Step<'_>) -> bool {return key == probe;}

        }

        /// What the document stores, boxed: its own functions, which every part of it is the caller's trait through.
        trait Part {

            fn show(&self) -> String;

            fn number(&self) -> Option<f64> {return None;}

            fn children<'t>(&'t self, _each: &mut Each<'_,'t,Doc>) {}

        }

        impl<'t,P: Part + ?Sized> Json<'t> for &'t P {

            fn show(&self) -> String {return (**self).show();}

            fn number(&self) -> Option<f64> {return (**self).number();}

        }

        impl<'t,P: Part + ?Sized> Node<'t,Doc> for &'t P {

            fn nodes(&self, _: Option<&()>, each: &mut Each<'_,'t,Doc>) {let part: &'t P = *self; part.children(each);}

        }

        /// Its fields own their names.
        struct Object {fields: Vec<(String, Box<dyn Part>)>}
        struct List {items: Vec<Box<dyn Part>>}
        struct Text(String);
        struct Number(f64);

        impl Part for Object {

            fn show(&self) -> String {return format!("{{{}}}", self.fields.iter().map(|(name, part)| format!("{name:?}:{}", part.show())).collect::<Vec<_>>().join(","));}

            fn children<'t>(&'t self, each: &mut Each<'_,'t,Doc>) {

                for (name, part) in &self.fields {each.node(Step::Name(name.as_str()), &**part);}

            }

        }

        impl Part for List {

            fn show(&self) -> String {return format!("[{}]", self.items.iter().map(|part| part.show()).collect::<Vec<_>>().join(","));}

            fn children<'t>(&'t self, each: &mut Each<'_,'t,Doc>) {

                for (index, part) in self.items.iter().enumerate() {each.node(Step::Index(index), &**part);}

            }

        }

        impl Part for Text {fn show(&self) -> String {return format!("{:?}", self.0);}}

        impl Part for Number {

            fn show(&self) -> String {return self.0.to_string();}

            fn number(&self) -> Option<f64> {return Some(self.0);}

        }

        fn part(part: impl Part + 'static) -> Box<dyn Part> {return Box::new(part);}

        fn object(fields: Vec<(&str, Box<dyn Part>)>) -> Object {

            return Object {fields: fields.into_iter().map(|(name, part)| (name.to_string(), part)).collect()};

        }

        fn document() -> Object {

            return object(vec![

                ("title", part(Text("cups".to_string()))),
                ("a.b", part(Number(1.5))),
                ("two words", part(Number(2.0))),
                ("", part(Text("nameless".to_string()))),
                ("rows", part(List {items: vec![

                    part(object(vec![("full name", part(Text("mug".to_string()))), ("grams", part(Number(300.0)))])),
                    part(Number(7.0)),

                ]})),

            ]);

        }

        /// The caller's own rule for a typed line: pieces between slashes, a whole number being a position. The module never sees the line.
        fn steps(line: &str) -> impl Iterator<Item = Step<'_>> {

            return line.split('/').map(|piece| match piece.parse() {Result::Ok(index) => Step::Index(index), Result::Err(_) => Step::Name(piece)});

        }

        #[test]
        fn a_document_of_mixed_nodes_is_read_by_paths_of_names_and_positions() {

            let document = document();
            let root = Found::<Doc>::of(&document);

            assert_eq!(root.find([Step::Name("title")]).ok().unwrap().show(), "\"cups\"");
            assert_eq!(root.find([Step::Name("rows"), Step::Index(1)]).ok().unwrap().number(), Some(7.0));
            assert_eq!(root.find([Step::Name("rows"), Step::Index(0)]).ok().unwrap().show(), "{\"full name\":\"mug\",\"grams\":300}");

            // Keys with a dot, with a space, and an empty one are keys like any other.
            assert_eq!(root.find([Step::Name("a.b")]).ok().unwrap().number(), Some(1.5));
            assert_eq!(root.find([Step::Name("two words")]).ok().unwrap().number(), Some(2.0));
            assert_eq!(root.find([Step::Name("")]).ok().unwrap().show(), "\"nameless\"");
            assert!(root.find([Step::Name("a"), Step::Name("b")]).is_err(), "nothing was split at the dot");

            // A probe made of pieces of a string that is gone before the result is used.
            let found = {

                let typed = format!("{}/{}/full name", "rows", 0);

                root.find(steps(&typed)).ok().unwrap()

            };

            assert_eq!(found.show(), "\"mug\"");

            let Result::Err(miss) = root.find(steps("rows/2/grams")) else {panic!("the list has two items")};
            assert_eq!((miss.at, miss.last.show().starts_with('[')), (1, true));

            let Result::Err(miss) = root.find(steps("rows/0/grams/unit")) else {panic!("a number has no fields")};
            assert_eq!((miss.at, miss.last.number()), (3, Some(300.0)));

            let mut paths = Vec::new();
            let done = root.visit(|path, _| {paths.push(format!("{path:?}")); return Attempt::Ok(());});

            assert!(done.is_ok() && root.check().is_ok());
            assert_eq!(paths.len(), 9);
            assert_eq!(paths[6], "[Name(\"rows\"), Index(0), Name(\"full name\")]");

        }

        // The table -----------------------------------------------------------------------------------------------------------------------------------

        #[test]
        fn a_tabled_tree_answers_the_same_and_goes_on_below_the_table() {

            let tabled = Tabled::new(room(), whole).unwrap();

            assert_eq!(tabled.len(), 10, "three fixtures, three cups, two racks and two lines; the places need a context");
            assert_eq!(tabled.tree().fixtures.len(), 3);

            assert_eq!(tabled.find(["top shelf", "tea.cup"]).ok().unwrap().weight(), 150);
            assert_eq!(tabled.find(["low shelf", "mug"]).ok().unwrap().weight(), 310, "one key under two parents");
            assert_eq!(tabled.find(["top shelf", "rack", "back"]).ok().unwrap().label(), "line back", "a made node, tabled by value");
            assert_eq!(tabled.find([]).ok().unwrap().label(), "room");

            // Below the last tabled level the ordinary look-up carries on.
            let path = ["top shelf", "rack", "back", "first"];

            assert_eq!(tabled.find_in(&FORWARD, path).ok().unwrap().weight(), 40);
            assert_eq!(tabled.find_in(&BACKWARD, path).ok().unwrap().weight(), 50);

            let Result::Err(miss) = tabled.find(path) else {panic!("places need an order")};
            assert_eq!((miss.at, miss.last.label()), (3, "line back".to_string()));

            let Result::Err(miss) = tabled.find(["top shelf", "jug", "lid"]) else {panic!("there is no jug")};
            assert_eq!((miss.at, miss.last.label()), (1, "shelf top shelf".to_string()));

            // A probe made of pieces of a string that is gone before the result is used.
            let found = {

                let typed = String::from("top shelf|tea.cup");

                tabled.find(typed.split('|')).ok().unwrap()

            };

            assert_eq!(found.label(), "cup tea.cup");

        }

        #[test]
        fn a_second_tree_goes_through_the_same_table_without_a_new_allocation() {

            let first = room();
            let seal = first.seal.clone();

            let mut tabled = Tabled::new(first, whole).unwrap();
            let (capacity, slots) = (tabled.capacity(), tabled.slots.capacity());

            assert_eq!(Arc::strong_count(&seal), 2);

            let mut second = room();
            second.fixtures.truncate(2);
            second.fixtures.push(shelf("spare", vec![Cup::new("jug", 900)], &[], vec![]));

            assert!(tabled.replace(second).is_ok());

            assert_eq!(Arc::strong_count(&seal), 1, "the first tree is dropped");
            assert_eq!((tabled.capacity(), tabled.slots.capacity()), (capacity, slots), "no new allocation");
            assert_eq!(tabled.find(["spare", "jug"]).ok().unwrap().weight(), 900);
            assert!(tabled.find(["drawer"]).is_err(), "nothing of the first tree is left in the table");

        }

        #[test]
        fn a_table_reports_the_faults_of_the_load_check() {

            let mut twice = room();
            twice.fixtures.push(shelf("top shelf", vec![], &[], vec![]));

            assert!(message(Tabled::new(twice, whole)).contains("\"top shelf\""));

            let mut tabled = Tabled::new(room(), whole).unwrap();

            let mut twice = room();
            twice.fixtures.push(shelf("spare", vec![Cup::new("mug", 1), Cup::new("mug", 2)], &[], vec![]));

            let said = message(tabled.replace(twice));
            assert!(said.contains("\"mug\"") && said.contains("\"spare\""), "{said}");

            // The faulty tree is in place with an empty table, and still answers.
            assert_eq!(tabled.len(), 0);
            assert_eq!(tabled.find(["spare", "mug"]).ok().unwrap().weight(), 1);
            assert_eq!(tabled.find_in(&FORWARD, ["top shelf", "rack", "front", "third"]).ok().unwrap().weight(), 3);

            assert!(Tabled::new(nest(DEPTH), chain).is_ok());
            assert!(message(Tabled::new(nest(DEPTH + 1), chain)).contains("deeper"));

        }

        #[test]
        fn many_threads_look_things_up_under_read_guards_and_a_reload_waits_for_none_of_their_answers() {

            fn shared<T: Send + Sync>() {}

            shared::<Found<'static,Kitchen>>();
            shared::<Tabled<Room,Kitchen>>();

            let rooms = [RwLock::new(Tabled::new(room(), whole).unwrap()), RwLock::new(Tabled::new(room(), whole).unwrap())];

            let weights: Vec<u32> = std::thread::scope(|scope| {

                let threads: Vec<_> = (0..4).map(|n| {

                    let rooms = &rooms;

                    return scope.spawn(move || {

                        let weighed = {

                            let guard = rooms[n % 2].read().unwrap();

                            guard.find_in(&FORWARD, ["top shelf", "rack", "front", PLACES[n % 3]]).ok().unwrap().weigh()

                        };

                        // The guard is gone: a reload of this root would not wait for what is done with the answer.
                        return weighed.weight;

                    });

                }).collect();

                return threads.into_iter().map(|thread| thread.join().unwrap()).collect();

            });

            assert_eq!(weights, [1, 2, 3, 1]);

            // Two roots of the same types share nothing.
            assert!(rooms[0].write().unwrap().replace(Room {fixtures: Vec::new(), seal: Arc::new(())}).is_ok());
            assert!(rooms[0].read().unwrap().find(["drawer"]).is_err());
            assert!(rooms[1].read().unwrap().find(["drawer"]).is_ok());

        }

    }

}

mod pathing {

    pub use types::*;

    use super::*;
    use std::path::*;
    use std::ffi::*;
    use std::marker::PhantomData;

    const COPY_PAT: [&str; 2] = ["(_Copy_", ")"];
    const UNIQUE_TAG: &str = "_UNQ_NAME_";
    /// What a `VideoPath`'s name may end in.
    pub const VIDEO_EXTENSIONS: [&str; 7] = ["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm"];

    /// A path kept as a `String` and typed by what it points at; the typed forms (`FilePath`, `DirPath`, ...) are checked against the file system when `cast` makes them, not afterwards.
    #[derive(Debug, Clone)]
    pub struct StrPath<T: PathType = ANY> {path: String, valid_utf8: bool, phant: PhantomData<T>}
    pub type FilePath = StrPath<FILE>;
    pub type DirPath = StrPath<DIRECTORY>;
    pub type SymPath = StrPath<SYMLINK>;
    pub type VideoPath = StrPath<VIDEO>;
    pub type TmpPath = StrPath<TMPFILE>;

    /// Creating the path on disk; from `StrPath::build`.
    pub struct BUILD<T> {path: T}
    /// Disk operations on the path (create, copy, trash); from `StrPath::dio`.
    pub struct DIO<T> {path: T}
    /// Metadata, and names derived from this one; from `StrPath::meta`.
    pub struct META<T> {path: T}

    macro_rules! Wrapper {

        ($Name:ident) => {

            impl<T> $Name<T> {

                pub const fn new(path: T) -> Self {return Self {path};}

                pub fn unwrap(self) -> T {return self.path;}

                pub fn dio(&self) -> DIO<&T> {return DIO::new(&self.path);}

                pub fn meta(&self) -> META<&T> {return META::new(&self.path);}

            }

            impl<T> std::ops::Deref for $Name<T> {type Target = T; fn deref(&self) -> &Self::Target {return &self.path;}}

            impl<T: AsRef<Path>> AsRef<Path> for $Name<T> {fn as_ref(&self) -> &Path {return self.path.as_ref();}}
            impl<T: PathType> AsRef<StrPath<T>> for $Name<StrPath<T>> {fn as_ref(&self) -> &StrPath<T> {return &self.path;}}

            impl<T: std::fmt::Display> std::fmt::Display for $Name<T> {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return self.path.fmt(f);}}
            
        };

    }
    
    macro_rules! Conversions {

        ($Type:ty) => {

            impl AsRef<$Type> for $Type {fn as_ref(&self) -> &$Type {return self;}}

            impl From<$Type> for StrPath {fn from(input: $Type) -> Self {return input.to_strpath();}}
            impl From<&$Type> for StrPath {fn from(input: &$Type) -> Self {return input.as_strpath().clone();}}

            impl<T: PathType> AttemptFrom<StrPath<T>> for $Type {fn attempt_from(input: StrPath<T>) -> Attempt<Self> {return Ok(input.cast()?);}}
            impl<T: PathType> AttemptFrom<&StrPath<T>> for $Type {fn attempt_from(input: &StrPath<T>) -> Attempt<Self> {return Ok(input.cast_ref()?.clone());}}
            impl<T: PathType> AttemptFrom<&&StrPath<T>> for $Type {fn attempt_from(input: &&StrPath<T>) -> Attempt<Self> {return Ok(input.cast_ref()?.clone());}}

            impl<T: PathType> AttemptInto<$Type> for StrPath<T> {fn attempt_into(self) -> Attempt<$Type> {return Ok(self.cast()?);}}
            impl<T: PathType> AttemptInto<$Type> for &StrPath<T> {fn attempt_into(self) -> Attempt<$Type> {return Ok(self.cast_ref()?.clone());}}
            impl<T: PathType> AttemptInto<$Type> for &&StrPath<T> {fn attempt_into(self) -> Attempt<$Type> {return Ok(self.cast_ref()?.clone());}}
            
        };

    }

    mod types {

        use sealed::Sealed;

        /// Sealed marker for what a `StrPath` points at.
        pub trait PathType: Copy + Sealed {const NAME: &'static str;}
        /// The kinds that name something on disk: every kind but `ANY`.
        pub trait StdFS: PathType {}
        pub trait FileType: StdFS {}

        #[derive(Debug, Copy, Clone)]
        pub struct ANY;
        #[derive(Debug, Copy, Clone)]
        pub struct FILE;
        #[derive(Debug, Copy, Clone)]
        pub struct DIRECTORY;
        #[derive(Debug, Copy, Clone)]
        pub struct SYMLINK;
        #[derive(Debug, Copy, Clone)]
        pub struct VIDEO;
        #[derive(Debug, Copy, Clone)]
        pub struct TMPFILE;

        impl PathType for ANY {const NAME: &'static str = "ANY";}
        impl PathType for FILE {const NAME: &'static str = "FILE";}
        impl StdFS for FILE {}
        impl FileType for FILE {}
        impl PathType for DIRECTORY {const NAME: &'static str = "DIRECTORY";}
        impl StdFS for DIRECTORY {}
        impl PathType for SYMLINK {const NAME: &'static str = "SYMLINK";}
        impl StdFS for SYMLINK {}
        impl PathType for VIDEO {const NAME: &'static str = "VIDEO";}
        impl StdFS for VIDEO {}
        impl FileType for VIDEO {}
        impl PathType for TMPFILE {const NAME: &'static str = "TMPFILE";}
        impl StdFS for TMPFILE {}
        impl FileType for TMPFILE {}

        mod sealed {

            use super::*;

            pub trait Sealed {}

            impl Sealed for ANY {}
            impl Sealed for FILE {}
            impl Sealed for DIRECTORY {}
            impl Sealed for SYMLINK {}
            impl Sealed for VIDEO {}
            impl Sealed for TMPFILE {}

        }
        
    }

    mod create {

        use super::*;

        Wrapper!(BUILD);

        impl BUILD<StrPath> {

            pub fn as_dir(self) -> Attempt<DirPath> {

                if !self.is_dir() {std::fs::create_dir_all(&self)?;}

                return Ok(self.path.cast()?);

            }

            pub fn as_file(self) -> Attempt<FilePath> {

                let reff = self.path.as_path();

                if let Some(parent) = reff.parent() {

                    if !parent.is_dir() {std::fs::create_dir_all(&parent)?;}

                }

                if !reff.is_file() {std::fs::File::create(&self)?;}

                return Ok(self.path.cast()?);

            }

        }

    }

    mod dio {

        use super::*;

        Wrapper!(DIO);

        impl<T: PathType> DIO<&StrPath<T>> {

            pub fn create_as_dir(&self) -> Attempt<DirPath> {

                if !self.is_dir() {std::fs::create_dir_all(self)?;}

                return Ok(self.cast_ref()?.clone());

            }

            pub fn create_as_file(&self) -> Attempt<FilePath> {

                if let Some(parent) = self.parent_as_strpath() {

                    if !parent.is_dir() {std::fs::create_dir_all(&parent)?;}

                }

                if !self.is_file() {std::fs::File::create(self)?;}

                return Ok(self.cast_ref()?.clone());

            }

        }

        impl<T: StdFS> DIO<&StrPath<T>> {

            pub fn copy_to(&self, overwrite: bool, dest: impl AsRef<DirPath>) -> Attempt<u64> {

                let fname = self.file_name();

                if fname.is_empty() {return Err!("File has no file name: {}", self.display());}

                let new_path = dest.as_ref().join(&*fname);

                return Ok(self.copy(overwrite, new_path)?);

            }

            pub fn copy(&self, overwrite: bool, dest: impl AsRef<Path>) -> Attempt<u64> {

                let dest: &Path = dest.as_ref();

                return if !overwrite && dest.exists() {

                    Err(Fail!("Destination path '{}' already exists.", dest.display()))
                
                } else {

                    println!("Copying '{}' to '{}'", self.display(), dest.display());

                    Ok(std::fs::copy(self, dest)?)

                };

            }

            pub fn trash(&self) -> Attempt<std::process::ExitStatus> {

                return Ok(std::process::Command::new("gio").arg("trash").arg("-f").arg("--").arg(self.as_path()).status()?);
                
            }

        }

    }

    mod meta {

        use super::*;

        Wrapper!(META);

        impl<T: AsRef<Path>> META<T> {

            pub fn metadata(&self) -> Attempt<std::fs::Metadata> {return Ok(self.path.as_ref().metadata()?);}

            pub fn size(&self) -> Attempt<u64> {return Ok(self.metadata()?.len());}

            /// The path with copy markers such as `(Copy)`, `(2)` and `.~1~` removed, or `None` if it has none.
            pub fn make_real_path(&self) -> Option<StrPath> {
                
                let dupe: &str = self.as_ref().to_str()?;
                let mut orig: String = dupe.to_string();

                loop { // Copy

                    let (start, mid) = match orig.split_once("(") {

                        Some(split) => split,
                        None => break,

                    };

                    let (mid, end) = match mid.split_once(")") {

                        Some(split) => split,
                        None => break,

                    };

                    if mid.to_ascii_lowercase().contains("copy") {

                        orig = start.trim().to_string() + end.trim(); continue;
                    
                    }

                    break;

                }
                
                loop { // Numbered Copy

                    let (start, mid) = match orig.split_once("(") {

                        Some(split) => split,
                        None => break,

                    };

                    let (mid, end) = match mid.split_once(")") {

                        Some(split) => split,
                        None => break,

                    };

                    if mid.is_numeric() {

                        orig = start.trim().to_string() + end.trim(); continue;
                    
                    }

                    break;

                }

                loop { // Backup Copy

                    let (start, mid) = match orig.split_once(".~") {

                        Some(split) => split,
                        None => break,

                    };

                    let (mid, end) = match mid.split_once("~") {

                        Some(split) => split,
                        None => break,

                    };

                    if mid.is_numeric() {

                        orig = start.trim().to_string() + end.trim(); continue;
                    
                    }

                    break;

                }

                loop { // Util Copy

                    let (start, mid) = match orig.split_once(COPY_PAT[0]) {

                        Some(split) => split,
                        None => break,

                    };

                    let (mid, end) = match mid.split_once(COPY_PAT[1]) {

                        Some(split) => split,
                        None => break,

                    };

                    if mid.is_numeric() {

                        orig = start.trim().to_string() + end.trim(); continue;
                    
                    }

                    break;

                }

                if dupe == &orig {return None;} else {return Some(orig.into());}

            }

        }

        impl<T: AsRef<StrPath>> META<T> {

            pub fn inc_copy(&self) -> StrPath {

                let mut output = self.as_ref().as_strpath().clone();

                if !output.file_stem().contains(COPY_PAT[0]) {

                    output = output.with_file_stem(|old_stem| {

                        return format!("{} {}1{}", old_stem, COPY_PAT[0], COPY_PAT[1]);

                    });

                    if !output.exists() {return output;}

                }
                
                let old_stem = output.file_stem().to_string();
                let p1 = old_stem.find(COPY_PAT[0]).unwrap() + COPY_PAT[0].len();
                let p2 = old_stem[p1..].chars()
                    .take_while(|c| c.is_ascii_digit())
                    .count() + p1;

                let mut num = old_stem[p1..p2].parse::<usize>()
                    .eprint()
                    .unwrap_or(1);

                loop {

                    output = output.with_file_stem(|_| {

                        format!("{}{num}{}", &old_stem[..p1], &old_stem[p2..])

                    });

                    if !output.exists() {return output;}

                    num += 1;

                }

            }

            pub fn get_new_unique_name(&self) -> StrPath {

                use std::sync::atomic::{AtomicU64, Ordering};

                static COUNTER: AtomicU64 = AtomicU64::new(0);

                return self.as_ref().with_file_stem(|old| {

                    let time = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();

                    return format!("{}{}{}-{}", old, UNIQUE_TAG, time, COUNTER.fetch_add(1, Ordering::Relaxed));

                });

            }

        }

    }

    mod strpath {

        use super::*;

        impl StrPath {

            pub fn from_str(path: impl Into<String>) -> Self {

                return Self {path: path.into(), valid_utf8: true, phant: PhantomData};
            
            }

            pub fn from_path(path: impl AsRef<Path>) -> Self {

                let path = path.as_ref();

                let path = match path.to_str() {
                    
                    Some(str) => return StrPath::from_str(str),

                    None => path.to_string_lossy(),
                
                };

                return Self {path: path.into_owned(), valid_utf8: false, phant: PhantomData};

            }

            pub fn home_dir() -> Attempt<Self> {

                const VAR: &str = {

                    #[cfg(unix)]
                    {"HOME"}

                    #[cfg(windows)]
                    {"USERPROFILE"}

                    #[cfg(not(any(unix, windows)))]
                    {""}

                };

                #[cfg(not(any(unix, windows)))]
                {return Err(Fail!("home_dir() is not available on this platform"));}

                return Ok(std::env::var(VAR)?.into());

            }

            pub fn cargo_manifest_dir() -> Attempt<Self> {return Ok(std::env::var("CARGO_MANIFEST_DIR")?.into());}

            pub fn current_exe() -> Attempt<Self> {return Ok(std::env::current_exe()?.into());}

            pub fn current_exe_parent() -> Attempt<Self> {return Ok(Self::current_exe()?.parent().into());}

        }

        impl<T: PathType> StrPath<T> {

            fn _check<U: PathType,P: AsRef<StrPath>>(input: P) -> Attempt<P> {

                return match U::NAME {

                    "ANY" => Ok(input),

                    "FILE" | "TMPFILE" => FilePath::check(input),

                    "DIRECTORY" => DirPath::check(input),

                    "SYMLINK" => SymPath::check(input),

                    "VIDEO" => VideoPath::check(input),

                    _ => unreachable!("Invalid PathType"),

                };

            }

            // ---------------------------------------------------------------------- Accessors -----------------------------------------------------------------------

            pub const fn as_strpath(&self) -> &StrPath {return unsafe{std::mem::transmute(self)};}

            pub const fn to_strpath(self) -> StrPath {return unsafe{std::mem::transmute(self)};}

            pub const fn as_str(&self) -> &str {return self.path.as_str();}

            pub fn as_path(&self) -> &Path {return self.path.as_ref();}

            pub const fn is_valid_utf8(&self) -> bool {return self.valid_utf8;}

            pub const fn build(self) -> BUILD<Self> {return BUILD::new(self);}

            pub const fn dio(&self) -> DIO<&Self> {return DIO::new(self);}

            pub const fn meta(&self) -> META<&Self> {return META::new(self);}

            // ---------------------------------------------------------------- String Functionalities ----------------------------------------------------------------

            pub fn replace(&self, from: impl AsRef<str>, to: impl AsRef<str>) -> StrPath {return self.path.replace(from.as_ref(), to.as_ref()).into();}

            pub fn split_once(&self, pat: impl AsRef<str>) -> Option<(&str, &str)> {return self.path.split_once(pat.as_ref());}

            pub fn contains(&self, pattern: impl AsRef<str>) -> bool {return self.path.contains(pattern.as_ref());}

            pub fn find(&self, pattern: impl AsRef<str>) -> Option<usize> {return self.path.find(pattern.as_ref());}

            pub fn starts_with(&self, pattern: impl AsRef<str>) -> bool {return self.path.starts_with(pattern.as_ref());}

            pub fn ends_with(&self, pattern: impl AsRef<str>) -> bool {return self.path.ends_with(pattern.as_ref());}

            // ----------------------------------------------------------------- Path Functionalities -----------------------------------------------------------------

            pub fn cast<U: PathType>(self) -> Attempt<StrPath<U>> {

                let Self {path, valid_utf8, ..} = Self::_check::<U,_>(self)?;

                return Ok(StrPath {path, valid_utf8, phant: PhantomData});
            
            }

            pub fn cast_ref<U: PathType>(&self) -> Attempt<&StrPath<U>> {

                return Ok(unsafe{std::mem::transmute(Self::_check::<U,_>(self)?)});
            
            }

            pub fn file_name(&self) -> &str {return self.as_path().file_name().and_then(|s| s.to_str()).unwrap_or_default();}

            pub fn extension(&self) -> &str {return self.as_path().extension().and_then(|s| s.to_str()).unwrap_or_default();}

            pub fn file_stem(&self) -> &str {return self.as_path().file_stem().and_then(|s| s.to_str()).unwrap_or_default();}

            pub fn parent(&self) -> &str {return self.as_path().parent().and_then(|s| s.to_str()).unwrap_or_default();}

            pub fn parent_as_strpath(&self) -> Option<StrPath> {return self.as_path().parent().map(|p| p.into());}

            pub fn parent_as_dir(&self) -> Attempt<DirPath> {

                if let Some(parent) = self.parent_as_strpath() {return Ok(parent.cast()?);}

                return Err!("Path has no parent directory. Must be at the root? Path: {self}");
            
            }

            pub fn metadata(&self) -> Attempt<std::fs::Metadata> {

                return match self.as_path().metadata() {

                    Result::Ok(meta) => Ok(meta),

                    Result::Err(err) => Err!("{}. Path: {}", err, self),

                };
            
            }

            pub fn size(&self) -> u64 {return self.metadata().map(|m| m.len()).unwrap_or(0);}

            pub fn join(&self, other: impl AsRef<Path>) -> StrPath {return StrPath::from_path(self.as_path().join(other));}

            pub fn split(&self) -> Vec<&str> {return self.path.split(std::path::MAIN_SEPARATOR).collect();}

            pub fn new_name<'a,P: AsRef<str>,S: AsRef<str>,E: AsRef<str>>(
                
                &'a self, 
                convert_p: impl FnOnce(&'a str) -> P, 
                convert_s: impl FnOnce(&'a str) -> S, 
                convert_e: impl FnOnce(&'a str) -> E
            
            ) -> StrPath {
                
                let parent = convert_p(&self.parent());
                let parent = parent.as_ref();

                let stem = convert_s(&self.file_stem());
                let stem = stem.as_ref();

                let ext = convert_e(&self.extension());
                let ext = ext.as_ref();

                let needs_sep = !parent.is_empty();
                let needs_dot = !ext.is_empty();

                let mut output = String::with_capacity(

                    parent.len() 
                    + stem.len() 
                    + ext.len() 
                    + needs_sep as usize 
                    + needs_dot as usize

                );

                if needs_sep {output.push_str(parent); output.push(std::path::MAIN_SEPARATOR);}

                output.push_str(stem);

                if needs_dot {output.push('.'); output.push_str(ext);}

                return StrPath::from_str(output);

            }

            pub fn with_file_stem<AR: AsRef<str>>(&self, convert: impl FnOnce(&str) -> AR) -> StrPath {

                return self.new_name(|s| s, convert, |s| s);

            }

            pub fn as_buf_reader(&self) -> Attempt<std::io::BufReader<std::fs::File>> {

                return Ok(std::io::BufReader::new(
                    
                    std::fs::File::open(self).as_attempt().append_path(self)?

                ));

            }

        }

        impl<T: PathType> std::ops::Deref for StrPath<T> {type Target = Path; fn deref(&self) -> &Self::Target {return self.as_path();}}

        impl<T: PathType> std::fmt::Display for StrPath<T> {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "{}", self.path);}}

        impl<T: PathType> Eq for StrPath<T> {}
        impl<T: PathType> PartialEq for StrPath<T> {fn eq(&self, other: &Self) -> bool {return self.as_path() == other.as_path();}}

        impl<T: PathType> std::hash::Hash for StrPath<T> {fn hash<H: std::hash::Hasher>(&self, state: &mut H) {return self.as_path().hash(state);}}

        mod as_ref_borrow {

            use super::*;
            
            impl<T: PathType> AsRef<StrPath> for StrPath<T>  {fn as_ref(&self) -> &StrPath  {return self.as_strpath();}}

            impl<T: PathType> AsRef<str> for StrPath<T>  {fn as_ref(&self) -> &str {return self.as_str();}}
            impl<T: PathType> std::borrow::Borrow<str> for StrPath<T> {fn borrow(&self) -> &str {return self.as_str();}}
            impl<T: PathType> std::borrow::Borrow<str> for &StrPath<T> {fn borrow(&self) -> &str {return self.as_str();}}

            impl<T: PathType> AsRef<Path> for StrPath<T> {fn as_ref(&self) -> &Path {return self.as_path();}}
            impl<T: PathType> std::borrow::Borrow<Path> for StrPath<T> {fn borrow(&self) -> &Path {return self.as_ref();}}
            impl<T: PathType> std::borrow::Borrow<Path> for &StrPath<T> {fn borrow(&self) -> &Path {return self.as_ref();}}

            impl<T: PathType> AsRef<OsStr> for StrPath<T> {fn as_ref(&self) -> &OsStr {return self.as_path().as_ref();}}
            impl<T: PathType> std::borrow::Borrow<OsStr> for StrPath<T> {fn borrow(&self) -> &OsStr {return self.as_ref();}}
            impl<T: PathType> std::borrow::Borrow<OsStr> for &StrPath<T> {fn borrow(&self) -> &OsStr {return self.as_ref();}}

        }

        mod conversions {

            use super::*;

            macro_rules! Convert {

                ($Type:ty [$($Impl:tt)*]) => {

                    impl From<$Type> for StrPath {$($Impl)*}

                    // FilePath

                    impl AttemptFrom<$Type> for FilePath {fn attempt_from(input: $Type) -> Attempt<Self> {return Ok(StrPath::from(input).cast()?);}}

                    impl AttemptInto<FilePath> for $Type {fn attempt_into(self) -> Attempt<FilePath> {return FilePath::attempt_from(self);}}

                    // DirPath

                    impl AttemptFrom<$Type> for DirPath {fn attempt_from(input: $Type) -> Attempt<Self> {return Ok(StrPath::from(input).cast()?);}}

                    impl AttemptInto<DirPath> for $Type {fn attempt_into(self) -> Attempt<DirPath> {return DirPath::attempt_from(self);}}

                    // SymPath

                    impl AttemptFrom<$Type> for SymPath {fn attempt_from(input: $Type) -> Attempt<Self> {return Ok(StrPath::from(input).cast()?);}}

                    impl AttemptInto<SymPath> for $Type {fn attempt_into(self) -> Attempt<SymPath> {return SymPath::attempt_from(self);}}

                    // VideoPath

                    impl AttemptFrom<$Type> for VideoPath {fn attempt_from(input: $Type) -> Attempt<Self> {return Ok(StrPath::from(input).cast()?);}}

                    impl AttemptInto<VideoPath> for $Type {fn attempt_into(self) -> Attempt<VideoPath> {return VideoPath::attempt_from(self);}}

                    // TmpPath deliberately gets no conversions here.
                    
                };

            }

            impl<T: PathType> From<&StrPath<T>> for StrPath<T> {fn from(input: &StrPath<T>) -> Self {return input.clone();}}

            impl<T: PathType> From<StrPath<T>> for String {fn from(input: StrPath<T>) -> Self {return input.path;}}
            impl<T: PathType> From<&StrPath<T>> for String {fn from(input: &StrPath<T>) -> Self {return input.as_str().to_string();}}

            Convert!(&str [fn from(input: &str) -> Self {return Self::from_str(input);}]);
            Convert!(&&str [fn from(input: &&str) -> Self {return Self::from_str(*input);}]);
            Convert!(String [fn from(input: String) -> Self {return Self::from_str(input);}]);
            Convert!(&String [fn from(input: &String) -> Self {return Self::from_str(input);}]);
            Convert!(std::borrow::Cow<'_,str> [fn from(input: std::borrow::Cow<'_,str>) -> Self {return Self::from_str(input);}]);
            Convert!(&std::borrow::Cow<'_,str> [fn from(input: &std::borrow::Cow<'_,str>) -> Self {return Self::from_str(input.clone());}]);
            
            Convert!(&Path [fn from(input: &Path) -> Self {return Self::from_path(input);}]);
            Convert!(PathBuf [fn from(input: PathBuf) -> Self {return Self::from_path(input);}]);
            Convert!(&PathBuf [fn from(input: &PathBuf) -> Self {return Self::from_path(input);}]);

            Convert!(&OsStr [fn from(input: &OsStr) -> Self {return Self::from_path(input);}]);
            Convert!(OsString [fn from(input: OsString) -> Self {return Self::from_path(input);}]);
            Convert!(&OsString [fn from(input: &OsString) -> Self {return Self::from_path(input);}]);

            Convert!(std::path::Component<'_> [fn from(input: std::path::Component) -> Self {return Self::from_path(input);}]);
            Convert!(&std::path::Component<'_> [fn from(input: &std::path::Component) -> Self {return Self::from_path(input);}]);

            Convert!(std::fs::DirEntry [fn from(input: std::fs::DirEntry) -> Self {return Self::from_path(input.path());}]);
            Convert!(&std::fs::DirEntry [fn from(input: &std::fs::DirEntry) -> Self {return Self::from_path(input.path());}]);

        }

    }

    mod filepath {

        use super::*;
        use std::io::Write;

        impl FilePath {

            pub fn check<P: AsRef<StrPath>>(path: P) -> Attempt<P> {

                let reff = path.as_ref();

                if !reff.is_file() {return Err!("Path is not a valid file path: {}", reff.display());}

                if reff.is_symlink() {return Err!("File cannot be a symlink: {}", reff.display());}

                return Ok(path);

            }
            
        }

        impl<T: StdFS> StrPath<T> {

            pub fn trunc(&self, input: impl AsRef<[u8]>) -> Attempt<()> {

                let mut file = std::fs::OpenOptions::new()
                    .create(true)
                    .read(true)
                    .write(true)
                    .open(self)?;

                file.set_len(0)?; // Truncate the file

                file.write_all(input.as_ref())?; return Ok(file.flush()?);
            
            }

            /// This function will create a file if it does not exist, and will entirely replace its contents if it does.
            pub fn write_bytes(&self, contents: impl AsRef<[u8]>) -> Attempt<()> {

                return Ok(std::fs::write(self, contents)?);
            
            }

            pub fn read_to_string(&self) -> Attempt<String> {

                return std::fs::read_to_string(self).as_attempt().append_path(self);
            
            }

        }
        
        Conversions!(FilePath);

    }

    mod dirpath {

        use super::*;
        pub struct ReadDir<'a> {dir: &'a DirPath, recursive: bool, filter: Option<fn(&Path) -> bool>}

        impl DirPath {

            pub fn home_dir() -> Attempt<Self> {return Ok(std::env::var("HOME")?.attempt_into()?);}

            /// The system temp directory itself; `temp_dir_random` makes a fresh subdirectory of it.
            pub fn temp_dir() -> Attempt<Self> {
                
                return Ok(StrPath::from_path(std::env::temp_dir()).cast()?);
            
            }

            /// Not cryptographically random or secure.
            pub fn temp_dir_random() -> Attempt<Self> {

                use std::time::{SystemTime, UNIX_EPOCH};

                let mut state = SystemTime::now()
                    .duration_since(UNIX_EPOCH)?
                    .as_nanos() as u64;

                // xorshift64 (Marsaglia 2003) — one round of mixing
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                
                return Ok(StrPath::from_path(std::env::temp_dir())
                    .join(format!("{state}"))
                    .build()
                    .as_dir()?);
            
            }

            pub fn check<P: AsRef<StrPath>>(path: P) -> Attempt<P> {

                let reff = path.as_ref();

                if !reff.is_dir() {return Err!("Path is not a valid directory path: {}", reff.display());}

                if reff.is_symlink() {return Err!("Directory cannot be a symlink: {}", reff.display());}

                return Ok(path);

            }

            pub fn read_dir(&self, recursive: bool) -> ReadDir<'_> {return ReadDir {dir: self, recursive, filter: None};}

            pub fn create_file(&self, file_name: impl AsRef<str>) -> Attempt<FilePath> {

                let file_path = self.join(file_name.as_ref());

                if !file_path.is_file() {std::fs::File::create(&file_path)?;}

                return Ok(file_path.cast()?);

            }

            pub fn is_empty_dir(&self) -> Attempt<bool> {

                return Ok(std::fs::read_dir(self)
                    .as_attempt()
                    .append_path(self)?
                    .next()
                    .is_none());
            
            }

            pub fn join_and_create<V: PathType>(&self, other: impl AsRef<Path>) -> Attempt<StrPath<V>> {

                return Ok(match V::NAME {

                    "ANY" => self.join(other).cast()?,

                    "DIRECTORY" => self.join(other).dio().create_as_dir()?.cast()?,
                    
                    "FILE" => self.join(other).dio().create_as_file()?.cast()?,

                    _ => unreachable!("Unsupported PathType for join_and_create: {}", V::NAME),
                
                });
            
            }

        }

        impl<'a> ReadDir<'a> {

            pub const fn with_filter(mut self, filter: fn(&Path) -> bool) -> Self {self.filter = Some(filter); return self;}

            pub fn all(&self) -> HashSet<StrPath> {return self.get();}

            pub fn files(&self) -> HashSet<FilePath> {return self.get();}

            pub fn dirs(&self) -> HashSet<DirPath> {return self.get();}

            pub fn videos(&self) -> HashSet<VideoPath> {return self.get();}

            pub fn get<T: PathType>(&self) -> HashSet<StrPath<T>> {

                let mut out = HashSet::new();

                if !self.dir.is_dir() {return out;}

                let mut reads = match std::fs::read_dir(self.dir) {

                    Result::Err(err) => {eprintln!("{err}"); return out;},
                    Result::Ok(read) => vec![read],

                };

                while let Some(read) = reads.pop() {

                    out.reserve(read.size_hint().0);

                    for entry in read {

                        let entry: StrPath = match entry {

                            Result::Err(err) => {eprintln!("{err}"); continue;},

                            Result::Ok(entry) => entry.path().into(),

                        };

                        if self.recursive && entry.is_dir() {

                            if let Some(read) = entry.read_dir().eprint() {reads.push(read);}

                        }

                        if let Some(filter) = self.filter {if !filter(&entry) {continue;}}

                        if let Ok(entry) = entry.cast() {out.insert(entry);}

                    }
                    
                }

                return out;

            }

        }

        Conversions!(DirPath);

    }

    mod sympath {

        use super::*;

        impl SymPath {

            pub fn check<P: AsRef<StrPath>>(path: P) -> Attempt<P> {

                let reff = path.as_ref();

                if !reff.is_symlink() {return Err!("Path is not a valid symlink path: {}", reff.display());}

                return Ok(path);

            }

        }

        Conversions!(SymPath);

    }

    mod videopath {

        use super::*;

        impl VideoPath {

            pub fn check<P: AsRef<StrPath>>(mut path: P) -> Attempt<P> {

                path = FilePath::check(path)?;

                let reff = path.as_ref();

                for ext in VIDEO_EXTENSIONS {

                    if reff.ends_with(ext) {return Ok(path);}

                }

                return Err!("File was not a valid video file path: {}", reff.display());

            }

        }

        Conversions!(VideoPath);

    }

    mod tmp_path {

        use super::*;

        /// Intentionally has no `check` function.
        impl TmpPath {
            
            pub fn create() -> Attempt<Self> {

                #[cfg(target_os = "linux")]
                {

                    let output = std::process::Command::new("mktemp")
                        .arg("--tmpdir")
                        .output()?
                        .stdout;

                    let output = StrPath::from(String::from_utf8_lossy(&output).trim());

                    FilePath::check(&output)?;

                    return Ok(output.cast()?);

                }

                #[cfg(not(target_os = "linux"))]
                {return Err!("TmpPath::create() is only available on Linux");}

            }

        }

        Conversions!(TmpPath);

    }

}

mod array {
    
    use super::*;
    use std::mem::*;

    /// A fixed-capacity, const-buildable vector. Only `[..len]` is ever initialised or read.
    ///
    /// Never drops its elements: there is no `Drop` impl, so a non-`Copy` `T` is leaked when the
    /// `Array` is dropped, and an element is leaked when `dec` discards it. This is memory-safe
    /// (like `mem::forget`) and sometimes useful, but not what you want for `String`, `Vec`, etc.
    pub struct Array<T,const N: usize> {ary: [MaybeUninit<T>; N], len: usize}
    /// A fixed-capacity string of UTF-8 bytes; not NUL-terminated, and unrelated to `std::ffi::CStr`.
    pub type CStr<const N: usize = 500> = Array<u8,N>;

    #[inline] const fn min(a: usize, b: usize) -> usize {return if a < b {a} else {b};}

    macro_rules! Append {() => {impl [const] AsRef<[T]> + [const] Destruct};}

    impl<T,const N: usize> Array<T,N> where T: Copy {

        pub const fn new(input: Append!()) -> Self {
            
            return Self::empty().append(input.as_ref());
        
        }

        pub const fn append(mut self, other: Append!()) -> Self {

            let other = other.as_ref();
            let end = min(other.len(), self.space());
            let mut i = 0;

            while i < end {

                self.ary[self.len] = MaybeUninit::new(other[i]); self.len += 1; i += 1;

            }

            return self;

        }

        pub const fn prefix(self, other: Append!()) -> Self {
            
            return Self::new(other).append(self.as_slice());
        
        }

    }

    impl<T,const N: usize> Array<T,N> {

        /// If `T` isn't `Copy`, the elements are never dropped (see `Array`).
        pub const fn empty() -> Self {

            return Self {ary: [const {MaybeUninit::uninit()}; N], len: 0};
        
        }

        pub const fn push(&mut self, val: T) {self.ary[self.len] = MaybeUninit::new(val); self.len += 1;}

        pub const fn add(mut self, val: T) -> Self {self.push(val); return self;}
        
        pub const fn set(&mut self, idx: usize, val: T) -> Option<T> where T: [const] std::marker::Destruct {

            if idx == self.len && self.len < N {

                self.ary[idx] = MaybeUninit::new(val); self.len += 1;

                return None;

            }

            if idx > self.len || idx == N {return None;}

            // SAFETY: `idx < len`, so the slot is initialised.
            return Some(std::mem::replace(unsafe {self.ary[idx].assume_init_mut()}, val));

        }

        pub const fn get(&self, idx: usize) -> Option<&T> {

            if idx >= self.len {return None;}

            return Some(unsafe {self.ary[idx].assume_init_ref()});
        
        }

        pub const fn dec(mut self) -> Self {if self.len > 0 {self.len -= 1;} return self;}

        pub const fn pop(&mut self) -> Option<T> {

            if self.len == 0 {return None;}

            self.len -= 1;

            return Some(unsafe {self.ary[self.len].assume_init_read()});

        }

        pub const fn len(&self) -> usize {return self.len;}

        pub const fn is_empty(&self) -> bool {return self.len == 0;}

        pub const fn space(&self) -> usize {return N - self.len;}

        pub const fn as_slice(&self) -> &[T] {return unsafe {std::slice::from_raw_parts(self.ary.as_ptr() as *const T, self.len)};}

        pub const fn as_mut_slice(&mut self) -> &mut [T] {return unsafe {std::slice::from_raw_parts_mut(self.ary.as_mut_ptr() as *mut T, self.len)};}

        pub fn iter(&self) -> core::slice::Iter<'_,T> {return self.as_slice().iter();}

    }

    impl<T,const N: usize> Copy for Array<T,N> where T: Copy {}
    impl<T,const N: usize> Clone for Array<T,N> where T: Copy {fn clone(&self) -> Self {return *self;}}

    impl<T,const N: usize> AsRef<Array<T,N>> for Array<T,N> {fn as_ref(&self) -> &Array<T,N> {return self;}}

    impl<T,const N: usize> Eq for Array<T,N> where T: Eq {}
    impl<T,const N: usize> PartialEq for Array<T,N> where T: PartialEq {fn eq(&self, other: &Self) -> bool {return self.as_ref() == other.as_ref();}}

    impl<'a,T,const N: usize> IntoIterator for &'a Array<T,N> where T: Copy {

        type Item = &'a T;
        type IntoIter = std::slice::Iter<'a,T>;

        fn into_iter(self) -> Self::IntoIter {return self.iter();}

    }

    impl<const N: usize> CStr<N> {

        pub const fn from_str(input: &str) -> Self {return Self::zeroed().append(input.as_bytes());}

        pub const fn zeroed() -> Self {return Self {ary: [MaybeUninit::new(0); N], len: 0};}

        pub const fn as_str(&self) -> &str {return unsafe {core::str::from_utf8_unchecked(self.as_slice())};}

        pub fn to_string(self) -> String {return self.as_str().to_string();}

    }

    impl<const N: usize> std::fmt::Display for CStr<N> {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "{}", self.as_str());}}
    impl<const N: usize> std::fmt::Debug for CStr<N> {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "{}", self.as_str());}}

    impl<const N: usize> std::hash::Hash for CStr<N> {fn hash<H: std::hash::Hasher>(&self, state: &mut H) {self.as_str().hash(state);}}

    impl<const N: usize> std::fmt::Write for CStr<N> {

        fn write_str(&mut self, buf: &str) -> std::fmt::Result {

            let buf = buf.as_bytes();
            let blen = buf.len();

            if blen > self.space() {return Result::Err(std::fmt::Error);}
            
            let mut i = 0;

            while i < blen {

                self.ary[self.len] = MaybeUninit::new(buf[i]); self.len += 1; i += 1;

            }

            return Result::Ok(());
        
        }
    
    }

    impl<const N: usize> std::io::Write for CStr<N> {

        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {

            let mut i = 0;

            for val in buf {

                if self.len >= N {break;}

                self.ary[self.len] = MaybeUninit::new(*val); self.len += 1; i += 1;

            }

            return Result::Ok(i);
        
        }

        fn flush(&mut self) -> std::io::Result<()> {return Result::Ok(());}
    
    }

    impl<const N: usize> AsRef<str> for CStr<N> {fn as_ref(&self) -> &str {return self.as_str();}}

    impl<const N: usize> From<&str> for CStr<N> {fn from(input: &str) -> Self {return CStr::from_str(input);}}
    impl<const N: usize> From<String> for CStr<N> {fn from(input: String) -> Self {return CStr::from_str(input.as_ref());}}
    impl<const N: usize> From<&String> for CStr<N> {fn from(input: &String) -> Self {return CStr::from_str(input.as_ref());}}

    #[cfg(test)]
    mod tests {

        use super::*;

        static HERE: &std::panic::Location<'static> = std::panic::Location::caller();

        /// References in the unused tail would be UB if they weren't `MaybeUninit`; this must const-evaluate.
        const PLACES: Array<&std::panic::Location<'static>,4> = Array::empty().add(HERE).add(HERE);

        #[test]
        fn const_built_array_of_references() {

            assert_eq!(PLACES.len(), 2);
            assert_eq!(PLACES.space(), 2);
            assert!(PLACES.get(1).is_some() && PLACES.get(2).is_none());

        }

        #[test]
        fn prefix_and_to_string_only_see_the_initialised_part() {

            let s: CStr<16> = CStr::from_str("world").prefix(b"hello ");

            assert_eq!(s.as_str(), "hello world");
            assert_eq!(s.to_string(), "hello world");

        }

        #[test]
        fn set_overwrites_or_fills_the_next_slot() {

            const fn swapped() -> (Array<u8,4>, Option<u8>, Option<u8>, Option<u8>) {

                let mut a: Array<u8,4> = Array::empty().add(1).add(2);
                let old = a.set(1, 9);
                let next = a.set(2, 7);
                let gap = a.set(4, 5);

                return (a, old, next, gap);

            }

            const R: (Array<u8,4>, Option<u8>, Option<u8>, Option<u8>) = swapped();

            assert_eq!(R.0.as_slice(), [1, 9, 7]);
            assert_eq!((R.1, R.2, R.3), (Some(2), None, None));

            let mut full: Array<u8,1> = Array::empty().add(1);
            assert_eq!(full.set(1, 2), None);
            assert_eq!(full.as_slice(), [1]);

        }

        #[test]
        fn append_truncates_at_capacity() {

            let a: Array<u8,3> = Array::new(&[1, 2]).append(&[3, 4, 5]);

            assert_eq!(a.as_slice(), [1, 2, 3]);

        }

    }

}

mod args {

    use super::*;
    use std::rc::Rc;

    pub struct Args {vec: Vec<Arg>, set: HashSet<Arg>, join: String}

    pub struct Arg {value: Rc<String>}

    impl Args {

        pub fn new() -> Self {return Self::new_from(std::env::args());}

        pub fn new_from(args: impl IntoIterator<Item = impl Into<String>>) -> Self {

            let rc_args: Vec<_> = args.into_iter()
                .map(|a| Arg {value: Rc::new(a.into())})
                .collect();

            let set: HashSet<_> = rc_args.iter().cloned().collect();

            let mut output = Self {vec: rc_args, set, join: String::new()};

            output.join = output.iter().join(" ");

            return output;

        }

        pub fn contains(&self, arg: impl AsRef<str>) -> bool {

            return self.set.contains(arg.as_ref());

        }

        pub fn find_wrapped(&self, prefix: &str, suffix: &str) -> Attempt<Option<&str>> {

            if let Some((_, mid)) = self.join.split_once(prefix) {

                if let Some((mid, _)) = mid.split_once(suffix) {

                    return Ok(Some(mid));

                } else {

                    return Err!("Missing {}<value>{} argument. Received: {}", prefix, suffix, self);

                }

            }

            for arg in self.iter() {

                if let Some(arg) = arg.strip_prefix(prefix) {

                    if let Some(arg) = arg.strip_suffix(suffix) {

                        return Ok(Some(arg));

                    } else {

                        return Err!("Missing {}<value>{} argument. Received: {}", prefix, suffix, self);

                    }

                } 

            }

            return Ok(None);

        }

        pub fn iter(&self) -> impl Iterator<Item = &str> {

            return self.vec.iter().map(|s| s.as_str());

        }

        /// The value attached to `flag`, accepting both `--flag value` and `--flag=value`.
        ///
        /// `Ok(None)` means the flag is absent, which is left to the caller to interpret; the error is the flag being present with no value, and an argument that itself looks like a flag does not count as one.
        pub fn flagged(&self, flag: &str) -> Attempt<Option<&str>> {

            let joined = format!("{flag}=");

            let mut rest = self.iter().skip_while(|arg| *arg != flag && !arg.starts_with(&joined));

            let Some(found) = rest.next() else {return Ok(None);};

            if let Some(value) = found.strip_prefix(&joined) {

                if value.is_empty() {return Err!("{}<value> is empty", joined);}

                return Ok(Some(value));

            }

            return match rest.next() {

                Some(value) if !value.starts_with('-') => Ok(Some(value)),

                _ => Err!("{} needs a value", flag),

            };

        }

    }

    impl Clone for Arg {fn clone(&self) -> Self {return Self {value: Rc::clone(&self.value)};}}

    impl std::ops::Deref for Args {type Target = Vec<Arg>; fn deref(&self) -> &Self::Target {return &self.vec;}}
    impl std::ops::Deref for Arg {type Target = String; fn deref(&self) -> &Self::Target {return &self.value;}}

    impl std::fmt::Debug for Args {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "{self}");}}
    impl std::fmt::Display for Args {
        
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

            let join = self.vec.iter()
                .skip(0)
                .map(|arg| arg.as_str())
                .join(", ");
            
            return write!(f, "[{join}]");
        
        }
    
    }

    impl Eq for Arg {}
    impl<T: AsRef<str>> PartialEq<T> for Arg {fn eq(&self, other: &T) -> bool {*self.value == other.as_ref()}}

    impl std::hash::Hash for Arg {fn hash<H: std::hash::Hasher>(&self, state: &mut H) {self.value.hash(state)}}

    impl AsRef<str> for Arg {fn as_ref(&self) -> &str {return &self.value;}}
    impl std::borrow::Borrow<str> for Arg {fn borrow(&self) -> &str {return &self.value;}}

}

mod menu {

    use super::*;

    const HCLR: &str = "\x1b[1;34m";  // header
    const HSTL: &str = "\x1b[1m";     // index
    const GCMT: &str = "\x1b[0;32m";  // description
    const UCLR: &str = "\x1b[0;33m";  // usage
    const HRST: &str = "\x1b[0m";

    /// One selectable row of a `menu`.
    pub struct Entry {pub name: String, pub desc: Option<String>, pub usage: Option<String>}


    pub fn get_from_cli<T>(prompt: impl AsRef<str>) -> Attempt<T> 
    where T: std::str::FromStr, <T as std::str::FromStr>::Err: std::fmt::Debug {

        use std::io::Write;

        let mut input = String::new();

        loop {

            println!("{}", prompt.as_ref());

            std::io::stdout().flush()?;

            if std::io::stdin().read_line(&mut input)? == 0 {

                return Err!("Reached end of input while waiting for: {}", prompt.as_ref());

            }

            match T::from_str(input.trim()) {

                Result::Ok(val) => return Ok(val),
                
                Result::Err(err) => {

                    println!("Invalid input. Please try again.\nReason: {:?}. ", err);
                    
                    input.clear();
                
                },

            }

        }

    }

    pub fn user_input(patterns: &[impl AsRef<str>]) -> Attempt<&str> {

        use std::io::Write;

        let patterns = patterns.iter().map(|s| s.as_ref());
        let opts = patterns.clone().join("\n\t- ");

        println!("Please enter one of the following: \n\t- {opts}");
        
        loop {

            let mut input = String::new();

            std::io::stdout().flush()?;

            if std::io::stdin().read_line(&mut input)? == 0 {

                return Err!("Reached end of input while waiting for one of: {}", opts);

            }

            for pats in patterns.clone() {

                if pats == input.trim() {return Ok(pats);}

            }

            println!("Invalid input, try again with one of the following: {}", opts);

        }

    }

    pub fn confirm() -> Attempt<bool> {return Ok(user_input(&["y", "n"])? == "y");}

    /// Renders a 1-indexed list and reads a selection, reprompting until it is valid.
    ///
    /// Accepts a number or the entry name, matched case-insensitively with any `.sh` suffix optional; `Ok(None)` means the user chose 0 or closed stdin.
    pub fn menu(title: impl AsRef<str>, entries: &[Entry]) -> Attempt<Option<usize>> {

        let title = title.as_ref();

        loop {

            if !title.is_empty() {println!("\n{HCLR}{title}{HRST}\n");}

            for (i, entry) in entries.iter().enumerate() {

                match &entry.desc {

                    Some(desc) => println!("{HSTL}{}){HRST} {} - {GCMT}{desc}{HRST}", i + 1, entry.name),

                    None => println!("{HSTL}{}){HRST} {}", i + 1, entry.name),

                }

                if let Some(usage) = &entry.usage {println!("   {UCLR}Usage: {usage}{HRST}");}

            }

            println!();

            // Anything unreadable (Ctrl-D, closed pipe) is a request to leave.
            let Ok(input) = get_from_cli::<String>("Select (0 to exit): ") else {return Ok(None);};

            let input = input.trim();

            if input == "0" {return Ok(None);}

            if let Result::Ok(n) = input.parse::<usize>() {

                if n >= 1 && n <= entries.len() {return Ok(Some(n));}

            } else {

                let search = input.trim_end_matches(".sh").to_lowercase();

                if let Some(i) = entries.iter().position(|e| e.name.trim_end_matches(".sh").to_lowercase() == search) {

                    return Ok(Some(i + 1));

                }

            }

            println!("Invalid selection");

        }

    }

    mod entry {

        use super::*;

        impl Entry {

            pub fn new(name: impl Into<String>) -> Self {

                return Self {name: name.into(), desc: None, usage: None};

            }

            pub fn desc(mut self, desc: impl Into<String>) -> Self {

                let desc = desc.into();

                if !desc.is_empty() {self.desc = Some(desc);}

                return self;

            }

            pub fn usage(mut self, usage: impl Into<String>) -> Self {

                let usage = usage.into();

                if !usage.is_empty() {self.usage = Some(usage);}

                return self;

            }

        }

    }

}

mod static_str {

    use super::*;

    /// A string that lives for the program: literals as they are, others interned once.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
    #[repr(transparent)]
    pub struct StaticStr {pub str: &'static str}

    impl StaticStr {

        pub const DEFAULT: Self = Self::real("");

        pub const fn real(str: impl [const] Into<&'static str>) -> Self {return Self {str: str.into()};}

        /// Interned, so the same text is leaked once however often it is made.
        pub fn new(text: impl AsRef<str>) -> Self {

            static SEEN: LazyLock<Mutex<HashSet<StaticStr>>> = LazyLock::new(Default::default);

            let text = text.as_ref();
            let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());

            if let Some(output) = seen.get(text) {return *output;}

            let output = Self {str: Box::leak(text.to_string().into_boxed_str())};

            seen.insert(output);

            return output;

        }

        pub fn is_default(&self) -> bool {return self.str == StaticStr::DEFAULT.str;}

        pub const fn as_str(&self) -> &'static str {return self.str;}

    }

    impl std::ops::Deref for StaticStr {type Target = str; fn deref(&self) -> &str {return self.str;}}

    impl Default for StaticStr {fn default() -> Self {return Self::DEFAULT;}}
    impl Default for &StaticStr {fn default() -> Self {return &StaticStr::DEFAULT;}}

    impl std::fmt::Display for StaticStr {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return f.write_str(self.str);}}
    
    impl std::borrow::Borrow<str> for StaticStr {fn borrow(&self) -> &str {return self.str;}}

    impl AsRef<str> for StaticStr {fn as_ref(&self) -> &'static str {return self.str;}}
    impl AsRef<std::ffi::OsStr> for StaticStr {fn as_ref(&self) -> &'static std::ffi::OsStr {return self.str.as_ref();}}
    impl AsRef<std::path::Path> for StaticStr {fn as_ref(&self) -> &'static std::path::Path {return self.str.as_ref();}}
    impl AsRef<StaticStr> for StaticStr {fn as_ref(&self) -> &StaticStr {return self;}}

    impl From<&str> for StaticStr {fn from(text: &str) -> Self {return Self::new(text);}}
    impl From<String> for StaticStr {fn from(text: String) -> Self {return Self::new(text);}}
    impl From<&StaticStr> for StaticStr {fn from(text: &StaticStr) -> Self {return *text;}}

    impl PartialEq<str> for StaticStr {fn eq(&self, other: &str) -> bool {return self.str == other;}}
    impl PartialEq<&str> for StaticStr {fn eq(&self, other: &&str) -> bool {return self.str == *other;}}
    impl PartialEq<String> for StaticStr {fn eq(&self, other: &String) -> bool {return self.str == other;}}

    impl PartialEq<StaticStr> for &StaticStr {fn eq(&self, other: &StaticStr) -> bool {return self.str == other.str;}}
    impl PartialEq<&StaticStr> for StaticStr {fn eq(&self, other: &&StaticStr) -> bool {return self.str == other.str;}}

    impl Serialize for StaticStr {
        
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            
            return serializer.serialize_str(self.str);
        
        }
    
    }

    impl<'de> Deserialize<'de> for StaticStr {

        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            
            return Result::Ok(Self::new(String::deserialize(deserializer)?));
        
        }

    }

}

#[cfg(test)]
mod tests {

    use super::*;

    mod mu_var_pause_tests {

        use super::*;
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        #[test]
        fn close_wakes_every_waiter_and_ends_every_wait() {

            let var = Arc::new(MuVarPause::<u32>::default());
            let waiter = {let var = var.clone(); std::thread::spawn(move || var.wait_until(|n| *n > 10).is_none())};
            let timed = {let var = var.clone(); std::thread::spawn(move || {let start = Instant::now(); (var.wait_until_for(Duration::from_secs(5), |n| *n > 10).is_none(), start.elapsed())})};

            std::thread::sleep(Duration::from_millis(50));
            var.pause();
            var.close();

            assert!(waiter.join().unwrap(), "a waiter asleep with no timeout wakes with None, paused or not");

            let (none, took) = timed.join().unwrap();

            assert!(none && took < Duration::from_secs(1), "a timed waiter wakes at once, not at its timeout");
            assert!(var.is_closed());
            assert!(var.wait_until(|_| true).is_none() && var.wait_until_for(Duration::from_secs(5), |_| true).is_none(), "every later wait returns None, even with its condition met");

            *var.lock() = 7;

            assert_eq!(*var.lock(), 7, "lock still works after closing");

        }

    }

    mod const_iter_tests {

        const fn sum(set: &[u32]) -> u32 {

            let mut total = 0;

            ConstIter!(set, |val| total += *val);

            return total;

        }

        const fn doubled(mut set: [u32; 3]) -> [u32; 3] {

            ConstIter!(set, |i, mut val| *val = *val * 2 + i as u32);

            return set;

        }

        const fn sum_until(set: &[u32], limit: u32) -> u32 {

            let mut total = 0;

            ConstIter!(set, |val| {if !(total < limit) {break;} total += *val;});

            return total;

        }

        const fn bump(set: &mut [u32]) {ConstIter!(*set, |mut val| *val += 1);}

        const fn bumped(mut set: [u32; 2]) -> [u32; 2] {bump(&mut set); return set;}

        const fn sum_odd(set: &[u32]) -> u32 {

            let mut total = 0;

            ConstIter!(set, |val| {if *val % 2 == 0 {continue;} total += *val;});

            return total;

        }

        const SUM: u32 = sum(&[1, 2, 3]);
        const DOUBLED: [u32; 3] = doubled([1, 2, 3]);
        const BUMPED: [u32; 2] = bumped([1, 2]);
        const ODD: u32 = sum_odd(&[1, 2, 3, 4, 5]);

        #[test]
        fn iterates_in_const_context() {

            assert_eq!(SUM, 6);
            assert_eq!(sum(&[]), 0);
            assert_eq!(DOUBLED, [2, 5, 8]);
            assert_eq!(sum_until(&[5, 5, 5, 5], 10), 10);

        }

        #[test]
        fn takes_a_mut_slice_parameter() {assert_eq!(BUMPED, [2, 3]);}

        #[test]
        fn continue_moves_to_the_next_element() {assert_eq!(ODD, 9);}

        #[test]
        fn break_can_stop_before_the_first_element() {assert_eq!(sum_until(&[5, 5], 0), 0);}

        struct Levels {lower: usize, upper: usize, data: [u32; 4]}

        impl Levels {

            const fn range(&self) -> usize {

                let mut sum = 0;

                ConstIter!(self.lower..self.upper, |level| {if level == 3 {continue;} sum += level;});

                return sum;

            }

            const fn inclusive(&self, limit: usize) -> usize {

                let mut sum = 0;

                ConstIter!(self.lower..=self.upper, |level| {if !(sum < limit) {break;} sum += level;});

                return sum;

            }

            fn slice_of_set(&self) -> u32 {

                let mut sum = 0;

                ConstIter!(self.data[1..3], |val| sum += *val);

                return sum;

            }

        }

        const fn double(n: usize) -> usize {return n * 2;}

        const fn range_of_calls() -> usize {

            let mut sum = 0;

            ConstIter!(double(1)..double(3) + 1, |i| sum += i);

            return sum;

        }

        const LEVELS: Levels = Levels {lower: 1, upper: 6, data: [1, 2, 3, 4]};
        const RANGES: (usize, usize, usize, usize) = (LEVELS.range(), LEVELS.inclusive(100), LEVELS.inclusive(4), range_of_calls());

        #[test]
        fn iterates_ranges_in_const_context() {

            assert_eq!(RANGES, (12, 21, 6, 20));

            let mut count = 0;
            ConstIter!(4..2, |_i| count += 1);
            assert_eq!(count, 0);

        }

        #[test]
        fn a_range_inside_brackets_is_still_a_set() {assert_eq!(LEVELS.slice_of_set(), 5);}

        /// Not a slice: just `len` and the two pointer methods.
        struct Pair {a: [u32; 2]}

        impl Pair {

            const fn len(&self) -> usize {return 2;}
            const fn as_ptr(&self) -> *const u32 {return self.a.as_ptr();}
            const fn as_mut_ptr(&mut self) -> *mut u32 {return self.a.as_mut_ptr();}

        }

        const fn pair_sum(mut pair: Pair) -> u32 {

            let mut total = 0;

            ConstIter!(&mut pair, |mut val| *val += 1);
            ConstIter!(&mut pair, |val| total += *val);

            return total;

        }

        const PAIR: u32 = pair_sum(Pair {a: [1, 2]});

        #[test]
        fn works_on_any_type_with_len_and_a_pointer() {assert_eq!(PAIR, 5);}

        #[test]
        fn works_on_a_vec_at_runtime() {

            let mut set = vec![1u32, 2, 3];
            let mut seen = Vec::new();

            ConstIter!(&mut set, |mut val| *val *= 10);
            ConstIter!(&mut set, |i, val| {if i == 2 {break;} seen.push(*val);});

            assert_eq!((set, seen), (vec![10, 20, 30], vec![10, 20]));

        }

    }

    mod concat_tests {

        const A: &[&str] = &["a", "b"];
        const ALL: &[&str] = &Concat!(&str, A, &["c"]);

        #[test]
        fn joins_in_order_in_const_context() {

            assert_eq!(ALL, ["a", "b", "c"]);
            assert_eq!(Concat!(u8, [1u8, 2], [3u8; 0]), [1, 2]);

        }

    }

}