//! The `Attempt`/`Fail` error system: `Attempt<T>` is the crate's result type, and a `Fail` is a message
//! plus the source places it was made at and passed through with `?`. `src` holds the function
//! names a `Fail` shows beside each place.

pub use attempt::{Attempt, Attempt::*};
pub use fail::Fail;
#[doc(hidden)]
pub use src::register as src_register;

use super::*;
use std::fmt::{Display, Debug};
use std::panic::Location;
use std::convert::Infallible;

pub type Place = &'static std::panic::Location<'static>;

/// The compile-time source tables, one per package: the function names a `Fail` shows beside each place. `SrcScan!` reads a crate's
/// `src/` as it compiles, so they answer for the last build.
mod src {

    use super::*;
    use table::*;
    use std::sync::*;

    static BOOK: LazyLock<RwLock<Vec<Package>>> = LazyLock::new(|| RwLock::new(vec![Table::new(crate::SrcScan!()).package()]));

    /// `(line of the fn keyword, name)`.
    pub type Traced = (u32, &'static str);
    /// `(file relative to the manifest, its functions by line)`.
    pub type Rows = (&'static str, &'static [Traced]);
    /// What `SrcScan!` writes, plain data because a proc macro can name none of this crate's types: `(package, the registering file as rustc names it, files by name)`.
    pub type Raw = (&'static str, &'static str, &'static [Rows]);

    /// The function a place falls in.
    pub fn name(place: Place) -> Option<&'static str> {

        let book = BOOK.read().unwrap_or_else(PoisonError::into_inner);

        // The longest prefix wins: a workspace member under another package's `src/` is in both tables.
        return book.iter().filter_map(|package| package.find(place.file(), place.line())).max_by_key(|found| found.0).map(|found| found.1);

    }

    /// What `SrcCrate!()` calls, and all of this module that a depending crate can reach: it can add its own table and read no one's.
    #[doc(hidden)]
    pub fn register(raw: &'static Raw) {

        let table = Table::new(*raw);
        let mut book = BOOK.write().unwrap_or_else(PoisonError::into_inner);

        // A package already there keeps its first table, silently: two crates registering is the normal case.
        if book.iter().all(|package| package.table.name() != table.name()) {book.push(table.package());}

    }

    mod table {

        use super::*;

        /// One package's table: its name, the registering file as rustc names it, and its files by name.
        #[derive(Clone, Copy)]
        pub struct Table {

            name: &'static str,
            file: &'static str,
            rows: &'static [Rows],

        }

        /// A table with what rustc puts before the names of its files, if the registering file is one of them.
        #[derive(Clone, Copy)]
        pub struct Package {pub table: Table, named: Option<&'static str>}
        /// A file name in which `\` and `/` are one character.
        #[derive(Clone, Copy)]
        pub struct Slashed<'a> {str: &'a str}

        impl Table {

            pub const fn new((name, file, rows): Raw) -> Self {return Self {name, file, rows};}

            pub const fn name(&self) -> &'static str {return self.name;}

            // rustc names a file relative to the workspace root or by absolute path; what stands before the registering file's manifest-relative name stands before every file of the package.
            pub const fn package(self) -> Package {

                let mut named: Option<&'static str> = None;

                // the shortest: the registering file's name ends with one file of the table only, unless one file's name ends another's
                crate::ConstIter!(self.rows, |rows| if let Some(prefix) = Slashed::from(self.file).before(rows.0) {

                    match named {Some(was) if was.len() <= prefix.len() => {}, _ => named = Some(prefix)}

                });

                return Package {table: self, named};

            }

        }

        impl Package {

            /// How much of the place's file name is this package's prefix, and the last function at or before its line.
            pub fn find(&self, file: &str, line: u32) -> Option<(usize, &'static str)> {

                let named = self.named?;
                let file = Slashed::from(Slashed::from(file).after(named)?);
                let at = self.table.rows.binary_search_by(|rows| Slashed::from(rows.0).cmp(&file)).ok()?;
                let fns = self.table.rows[at].1;
                let next = fns.partition_point(|row| row.0 <= line);

                return Some((named.len(), fns.get(next.checked_sub(1)?)?.1));

            }

        }

        mod slashed {

            use super::*;

            const fn fold(byte: u8) -> u8 {return if byte == b'\\' {b'/'} else {byte};}

            impl<'a> Slashed<'a> {

                /// What stands before `end`, when this ends with it as whole path parts.
                pub const fn before(self, end: &str) -> Option<&'a str> {

                    let (all, end) = (self.str.as_bytes(), end.as_bytes());

                    if all.len() < end.len() {return None;}

                    let cut = all.len() - end.len();

                    crate::ConstIter!(0..end.len(), |i| if fold(all[cut + i]) != fold(end[i]) {return None;});

                    if (cut > 0 && fold(all[cut - 1]) != b'/') || !self.str.is_char_boundary(cut) {return None;}

                    return Some(self.split_at(cut).0.str);

                }

                /// What follows `start`, when this begins with it.
                pub const fn after(self, start: &str) -> Option<&'a str> {

                    let (all, start) = (self.str.as_bytes(), start.as_bytes());

                    if !self.str.is_char_boundary(start.len()) {return None;}

                    crate::ConstIter!(0..start.len(), |i| if fold(all[i]) != fold(start[i]) {return None;});

                    return Some(self.split_at(start.len()).1.str);

                }

                const fn split_at(self, mid: usize) -> (Self, Self) {

                    let (head, tail) = self.str.split_at(mid);

                    return (Self {str: head}, Self {str: tail});

                }

            }

            impl std::ops::Deref for Slashed<'_> {type Target = str; fn deref(&self) -> &Self::Target {return self.str;}}

            impl Eq for Slashed<'_> {}
            impl PartialEq for Slashed<'_> {fn eq(&self, other: &Self) -> bool {return self.cmp(other).is_eq();}}

            impl Ord for Slashed<'_> {
            
                fn cmp(&self, other: &Self) -> std::cmp::Ordering {
                
                    return self.str.bytes().map(fold).cmp(other.str.bytes().map(fold));
            
                }
        
            }
            impl PartialOrd for Slashed<'_> {fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {return Some(self.cmp(other));}}

            const impl<'a> From<&'a str> for Slashed<'a> {fn from(str: &'a str) -> Self {return Self {str};}}

        }

        #[cfg(test)]
        mod tests {

            use super::*;

            const OUTSIDE: Raw = ("outside", "/abs/x/src/main.rs", &[("src/lib.rs", &[(1, "first"), (10, "second")]), ("src/main.rs", &[(3, "main")])]);
            const MEMBER: Raw = ("member", "src/main.rs", &[("src/lib.rs", &[(2, "theirs")]), ("src/main.rs", &[(1, "main")])]);
            const ELSEWHERE: Raw = ("elsewhere", "examples/run.rs", &[("src/lib.rs", &[(1, "never")])]);

            #[test]
            fn a_place_is_in_the_last_function_at_or_before_its_line() {

                let outside = Table::new(OUTSIDE).package();

                assert_eq!(outside.find("/abs/x/src/lib.rs", 1).map(|found| found.1), Some("first"));
                assert_eq!(outside.find("/abs/x/src/lib.rs", 9).map(|found| found.1), Some("first"));
                assert_eq!(outside.find("/abs/x/src/lib.rs", 400).map(|found| found.1), Some("second"));
                assert_eq!(outside.find("/abs/x/src/main.rs", 2), None);
                assert_eq!(outside.find("\\abs\\x\\src\\lib.rs", 10).map(|found| found.1), Some("second"));

            }

            #[test]
            fn two_crates_with_the_same_file_names_each_answer_for_their_own() {

                let (outside, member) = (Table::new(OUTSIDE).package(), Table::new(MEMBER).package());

                assert_eq!(member.find("src/lib.rs", 5).map(|found| found.1), Some("theirs"));
                assert_eq!(outside.find("src/lib.rs", 5), None);
                assert_eq!(member.find("/abs/x/src/lib.rs", 5), None);
                assert_eq!(Table::new(ELSEWHERE).package().find("src/lib.rs", 5), None);

            }

        }

    }

    #[cfg(test)]
    mod tests {

        use super::*;

        #[test]
        fn a_crate_given_twice_is_kept_once_and_this_one_knows_its_own() {

            static MEMBER: Raw = ("member", "src/main.rs", &[("src/lib.rs", &[(2, "theirs")])]);

            register(&MEMBER);
            register(&MEMBER);

            assert_eq!(BOOK.read().unwrap().iter().filter(|package| package.table.name() == "member").count(), 1);
            assert_eq!(name(std::panic::Location::caller()), Some("fallible::src::tests::a_crate_given_twice_is_kept_once_and_this_one_knows_its_own"));

        }

    }

}

mod fail {

    use super::*;

    static EPRINT_FN: OnceLock<EchoFn> = OnceLock::new();
    static PANIC_FN: OnceLock<PanicFn> = OnceLock::new();

    pub type EchoFn = fn(Fail) -> Fail;
    pub type PanicFn = fn(Fail) -> !;

    pub enum Msg {Str(&'static str), String(String)}
    pub enum Places {Inline(Array<Place,{Fail::INLINE}>), Heap(Vec<Place>)}

    /// An error: a message and the source places it was made at and passed through, and a kind if its maker gave it one for a caller to tell it by.
    pub struct Fail {msg: Msg, places: Places, kind: Option<&'static str>}

    impl Fail {

        const INLINE: usize = 5;

        pub const fn new(msg: impl [const] Into<Msg>, place: Place, kind: Option<&'static str>) -> Self {

            return Fail {places: Places::Inline(Array::empty().add(place)), msg: msg.into(), kind};

        }

        pub const fn places(&self) -> &[Place] {

            return match &self.places {

                Places::Inline(places) => places.as_slice(),
                Places::Heap(places) => places.as_slice(),

            };

        }

        pub const fn msg(&self) -> &str {
            
            return match &self.msg {

                Msg::Str(s) => s,
                Msg::String(s) => s.as_str(),

            };
        
        }

        /// What kind of failure its maker called it; never printed, so a `Fail` reads the same with one as without.
        pub const fn kind(&self) -> Option<&'static str> {return self.kind;}

        /// The const counterpart of `push`: panics past the inline places, which in const is a compile error.
        pub const fn push_const(mut self, place: Place) -> Self {

            if let Places::Inline(ref mut places) = self.places {

                if places.space() > 0 {places.push(place); return self;}

            }

            panic!("Fail: more than 5 places in a const context")

        }

        /// Spills to the heap once the inline places are full.
        pub fn push(mut self, place: Place) -> Self {

            match self.places {

                Places::Inline(ref mut places) => {

                    if places.space() > 0 {

                        places.push(place);

                    } else {

                        let mut heap = Vec::with_capacity(Self::INLINE * 2);
                        heap.extend_from_slice(places.as_slice());
                        heap.push(place);

                        self.places = Places::Heap(heap);
                        
                    }
                
                },

                Places::Heap(ref mut places) => {places.push(place);},

            };

            return self;

        }

        /// Sets the process-wide hook that `eprint` calls in place of printing to stderr; panics if it is already set.
        pub fn set_fn_eprint(f: EchoFn) {EPRINT_FN.set(f).unwrap();}

        /// Sets the process-wide hook that `panic` calls in place of `std::panic!`; panics if it is already set.
        pub fn set_fn_panic(f: PanicFn) {PANIC_FN.set(f).unwrap();}

        pub fn msg_take(self) -> String {
            
            return match self.msg {

                Msg::Str(s) => s.to_string(),
                Msg::String(s) => s,

            };
        
        }

        pub fn msg_append(mut self, input: impl Display) -> Self {

            use std::fmt::Write;

            self.msg = match self.msg {

                Msg::Str(s) => Msg::String(format!("{s}{input}")),

                Msg::String(mut s) => {

                    writeln!(s, "{}", input).unwrap();

                    Msg::String(s)

                }

            };

            return self;

        }

        pub fn append_path(self, input: impl AsRef<std::path::Path>) -> Self {

            return self.msg_append(format!("\nPath: {}", input.as_ref().display()));

        }

        pub fn from_debug(msg: impl Debug, place: Place) -> Self {

            return Self::new(format!("{msg:?}"), place, None);

        }
        
        pub fn show(&self) -> String {

            use std::fmt::Write;

            let mut output = String::new();

            write!(&mut output, "{}\n", self.msg).unwrap();

            for (i, place) in self.places().iter().enumerate() {

                let mpath = src::name(place).unwrap_or("Unknown");

                writeln!(&mut output, "  {i}. File: {}, Line: {}, At: {mpath}", place.file(), place.line()).unwrap();

            }

            return output;

        }

        #[track_caller]
        pub fn eprint(self) {self.eprint_at(Location::caller());}

        #[track_caller]
        pub fn panic(self) -> ! {self.panic_at(Location::caller())}

        pub(in crate) fn eprint_at(mut self, place: Place) {

            self = self.push(place);

            if let Some(echo_fn) = EPRINT_FN.get() {

                echo_fn(self);

            } else {

                eprintln!("{self}");

            }
        
        }

        pub(in crate) fn panic_at(mut self, place: Place) -> ! {

            self = self.push(place);

            if let Some(panic_fn) = PANIC_FN.get() {

                panic_fn(self)

            } else {

                std::panic!("{self}")

            }

        }

    }

    impl Clone for Fail {

        fn clone(&self) -> Self {

            return Fail {msg: self.msg.clone(), places: self.places.clone(), kind: self.kind};

        }

    }

    impl std::error::Error for Fail {}

    impl From<Fail> for String {fn from(input: Fail) -> Self {return input.show();}}

    impl std::fmt::Display for Fail {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "{}", self.show());}}
    impl std::fmt::Debug for Fail {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "{}", self.show());}}

    impl AsRef<Fail> for Fail {fn as_ref(&self) -> &Fail {return self;}}

    mod helper {

        use super::*;

        // Msg ---------------------------------------------------
        
        impl Clone for Msg {

            fn clone(&self) -> Self {

                return match self {

                    Msg::Str(s) => Msg::Str(s),
                    Msg::String(s) => Msg::String(s.clone()),

                };

            }

        }

        const impl From<&'static str> for Msg {fn from(input: &'static str) -> Self {return Msg::Str(input);}}
        const impl From<String> for Msg {fn from(input: String) -> Self {return Msg::String(input);}}

        impl From<Msg> for String {

            fn from(input: Msg) -> Self {

                return match input {

                    Msg::Str(s) => s.to_string(),
                    Msg::String(s) => s,

                };

            }

        }

        impl Display for Msg {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                return match self {

                    Msg::Str(s) => write!(f, "{}", s),
                    Msg::String(s) => write!(f, "{}", s),

                };

            }

        }

        // Places ------------------------------------------------

        impl Clone for Places {

            fn clone(&self) -> Self {

                return match self {

                    Places::Inline(arr) => Places::Inline(*arr),
                    Places::Heap(vec) => Places::Heap(vec.clone()),

                };

            }

        }

    }

}

mod attempt {

    use super::*;

    /// The crate's result type, usable with `?`: `Ok(T)` or `Err(Fail)`.
    pub enum Attempt<T> {Ok(T), Err(Fail)}

    impl<T> Attempt<T> {

        pub const fn is_ok(&self) -> bool {return if let Attempt::Ok(_) = self {true} else {false};}

        pub const fn is_err(&self) -> bool {return if let Attempt::Err(_) = self {true} else {false};}

        pub fn from<E: std::fmt::Debug>(input: Result<T,E>, place: Place) -> Self {

            return match input {

                Result::Ok(val) => Self::Ok(val),

                Result::Err(err) => Self::Err(Fail::from_debug(err, place)),

            };

        }

        #[track_caller]
        pub fn unwrap(self) -> T {
            
            return match self {

                Ok(val) => val,
                Err(fail) => fail.panic_at(Location::caller()),

            };

        }

        #[track_caller]
        pub fn eprint(self) -> Option<T> {

            return match self {

                Ok(val) => Some(val),

                Err(fail) => {fail.eprint_at(Location::caller()); return None;},

            }

        }

        pub fn unwrap_or(self, default: T) -> T {

            return match self {

                Ok(val) => val,
                Err(_) => default,

            };

        }

        pub fn unwrap_or_default(self) -> T where T: Default {

            return match self {

                Ok(val) => val,
                Err(_) => T::default(),

            };

        }

        pub fn append_msg(self, input: impl Display) -> Self {

            if let Attempt::Err(fail) = self {

                // on its own line: it is a fact about the failure, not the end of its sentence
                return Err(fail.msg_append(format!("\n{input}")));

            }

            return self;

        }

        pub fn append_path(self, input: impl AsRef<std::path::Path>) -> Self {

            if let Attempt::Err(fail) = self {

                return Err(fail.append_path(input));

            }

            return self;

        }

        pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Attempt<U> {

            return match self {

                Ok(val) => Ok(f(val)),
                Err(fail) => Err(fail),

            };

        }

        pub fn and_then<U>(self, f: impl FnOnce(T) -> Attempt<U>) -> Attempt<U> {

            return match self {

                Ok(val) => f(val),
                Err(fail) => Err(fail),

            };

        }

        pub fn ok(self) -> Option<T> {

            return match self {

                Ok(val) => Some(val),
                Err(_) => None,

            };

        }

        pub fn map_err<E>(self, f: impl FnOnce(Fail) -> E) -> Result<T,E> {

            return match self {

                Ok(val) => Result::Ok(val),
                Err(fail) => Result::Err(f(fail)),

            };

        }

    }

    impl<T> Attempt<Attempt<T>> {

        pub fn flatten(self) -> Attempt<T> {

            return match self {

                Ok(inner) => inner,

                Err(fail) => Err(fail),

            };

        }

    }

    impl<T> Attempt<Result<T,Fail>> {

        pub fn flatten(self) -> Attempt<T> {

            return match self {

                Ok(Result::Ok(inner)) => Ok(inner),

                Ok(Result::Err(err)) => Err(err),

                Err(fail) => Err(fail),

            };

        }

    }

    impl<T> Attempt<Option<T>> {

        /// The other way from `ExtOption::transpose`: an `Ok(None)` is `None`.
        pub fn transpose(self) -> Option<Attempt<T>> {
            
            return match self {
                
                Ok(Some(value)) => Some(Ok(value)),
                Ok(None) => None,
                Err(fail) => Some(Err(fail))

            };
            
        }

    }

    impl<T> Default for Attempt<T> where T: Default {fn default() -> Self {Ok(T::default())}}

    /// Collects as `Result` does: every `Ok` into the collection, or the first `Err` met, with nothing after it asked for.
    impl<T,V: FromIterator<T>> FromIterator<Attempt<T>> for Attempt<V> {

        fn from_iter<I: IntoIterator<Item = Attempt<T>>>(iter: I) -> Self {

            let mut fail = None;

            let all = iter.into_iter().map_while(|item| 
                
                match item {
                
                    Ok(value) => Some(value),
                    Err(e) => {fail = Some(e); None}
                }
            
            ).collect();

            return match fail {Some(e) => Err(e), None => Ok(all)};

        }

    }
    
    impl<T> Clone for Attempt<T> where T: Clone {

        fn clone(&self) -> Self {

            match self {

                Ok(val) => Ok(val.clone()),
                Err(fail) => Err(fail.clone()),

            }

        }
    }

    impl<T> std::fmt::Debug for Attempt<T> where T: std::fmt::Debug {

        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {

            match self {

                Ok(val) => write!(f, "Attempt::Ok({:?})", val),
                Err(fail) => write!(f, "Attempt::Err({fail})"),

            }

        }

    }

    impl<T> std::ops::Try for Attempt<T> {

        type Output = T;
        type Residual = Fail;

        fn from_output(val: T) -> Self {return Ok(val);}

        #[track_caller]
        fn branch(self) -> std::ops::ControlFlow<Self::Residual, Self::Output> {

            return match self {

                Ok(val) => std::ops::ControlFlow::Continue(val),

                Err(fail) => std::ops::ControlFlow::Break(

                    fail.push(Location::caller())

                ),

            };

        }

    }
    
    impl<T> std::ops::Residual<T> for Fail {type TryType = Attempt<T>;}

    impl<T> std::ops::FromResidual<Attempt<Infallible>> for Attempt<T> {
                    
        #[track_caller]
        fn from_residual(residual: Attempt<Infallible>) -> Self {

            return match residual {

                Err(fail) => Self::Err(fail.push(Location::caller())),

                _ => unreachable!(),

            };
        
        }

    }

    impl<T> std::ops::FromResidual<Result<Infallible,Fail>> for Attempt<T> {
                    
        #[track_caller]
        fn from_residual(residual: Result<Infallible,Fail>) -> Self {

            return match residual {

                Result::Err(fail) => Self::Err(fail.push(Location::caller())),

                _ => unreachable!(),

            };
        
        }

    }

    impl<T> std::ops::FromResidual<Fail> for Attempt<T> {
        
        #[track_caller]
        fn from_residual(residual: Fail) -> Self {
            
            return Self::Err(residual.push(Location::caller()));
        
        }

    }

    impl<T,E> std::ops::FromResidual<Fail> for Result<T,E> where E: From<Fail> {
        
        #[track_caller]
        fn from_residual(residual: Fail) -> Self {
            
            return Self::Err(E::from(residual.push(Location::caller())));
        
        }

    }

    impl<T> std::ops::FromResidual<Fail> for Option<T> {
            
        fn from_residual(_: Fail) -> Self {Self::None}

    }

}

mod conversions {

    use super::*;

    macro_rules! TryTrait {

        (impl[$($G:tt)*] $Type:ty |$Err:pat_param| $Body:expr) => {

            impl<$($G)*> From<$Type> for Fail {
                
                #[track_caller]
                fn from($Err: $Type) -> Self {

                    return Fail::from_debug($Body, Location::caller());
                
                }
            
            }

            impl<$($G)*T> std::ops::FromResidual<Result<Infallible,$Type>> for Attempt<T> {
                    
                #[track_caller]
                fn from_residual(residual: Result<Infallible,$Type>) -> Self {

                    return match residual {

                        Result::Err($Err) => Self::Err(
                            
                            Fail::from_debug($Body, Location::caller())
                        
                        ),

                        _ => unreachable!(),

                    };
                
                }

            }
            
        };

    }

    TryTrait!(impl[] std::io::Error |err| err);

    TryTrait!(impl[] std::fmt::Error |err| err);

    TryTrait!(impl[] std::env::VarError |err| err);

    TryTrait!(impl[] String |err| err);

    TryTrait!(impl[] std::num::ParseIntError |err| err);

    TryTrait!(impl[] std::num::ParseFloatError |err| err);

    TryTrait!(impl[] std::str::Utf8Error |err| err);

    TryTrait!(impl[] std::string::FromUtf8Error |err| err);

    TryTrait!(impl[] std::time::SystemTimeError |err| err);

    TryTrait!(impl[] serde_json::Error |err| err);

    #[cfg(feature = "client")]
    mod wasm {

        use super::*;

        TryTrait!(impl[] serde_wasm_bindgen::Error |err| err);

        TryTrait!(impl[] wasm_bindgen::JsValue |err| {
            
            if let Some(msg) = err.as_string() {
                    
                Fail::new(msg, Location::caller(), None)

            } else {

                Fail!("JsValue could not be converted to String")

            }

        });

        impl<T> std::ops::FromResidual<Attempt<Infallible>> for Result<T,wasm_bindgen::JsValue> {
                    
            #[track_caller]
            fn from_residual(residual: Attempt<Infallible>) -> Self {

                return match residual {

                    Err(err) => Result::Err(
                        
                        wasm_bindgen::JsValue::from(err.push(Location::caller()))
                    
                    ),

                    _ => unreachable!(),

                };
            
            }

        }

        impl wasm_bindgen::describe::WasmDescribe for Fail {
            
            fn describe() {<wasm_bindgen::JsValue as wasm_bindgen::describe::WasmDescribe>::describe();}
        
        }

        impl wasm_bindgen::convert::IntoWasmAbi for Fail {

            type Abi = <wasm_bindgen::JsValue as wasm_bindgen::convert::IntoWasmAbi>::Abi;

            fn into_abi(self) -> Self::Abi {return wasm_bindgen::JsValue::from(self).into_abi();}

        }

        impl From<Fail> for wasm_bindgen::JsValue {

            fn from(input: Fail) -> wasm_bindgen::JsValue {

                return wasm_bindgen::JsValue::from_str(input.to_string().as_str());

            }
        }

    }

    #[cfg(feature = "server")]
    mod warp_impls {

        use super::*;
        use warp::Reply;

        impl<T> Reply for Attempt<T> where T: Reply {

            fn into_response(self) -> warp::reply::Response {

                return self?.into_response();
            
            }

        }

        impl Reply for Fail {

            fn into_response(self) -> warp::reply::Response {

                self.eprint();

                return warp::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
            
            }

        }

        impl std::ops::FromResidual<Fail> for Box<dyn Reply> {

            fn from_residual(residual: Fail) -> Self {

                return Box::new(residual);
            
            }

        }

        impl std::ops::FromResidual<Fail> for warp::reply::Response {

            fn from_residual(residual: Fail) -> Self {

                return residual.into_response();
            
            }

        }

    }

    #[cfg(feature = "python")]
    mod python {

        use super::*;
        use pyo3::{CastError, prelude::*};

        TryTrait!(impl[] PyErr |err| err);

        TryTrait!(impl['a,'b,] CastError<'a,'b> |err| err);

    }

}

#[cfg(test)]
mod tests {

    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn an_optional_attempt_turns_inside_out_and_back() {

        fn half(n: Option<u32>) -> Attempt<Option<u32>> {return n.map(|n| if n % 2 == 0 {Ok(n / 2)} else {Err!("{n} is odd")}).transpose();}

        assert_eq!((half(Some(4)).ok(), half(None).ok()), (Some(Some(2)), Some(None)));
        assert!(matches!(half(Some(3)), Err(fail) if fail.msg().contains("3 is odd")));

        assert!(half(None).transpose().is_none());
        assert_eq!(half(Some(4)).transpose().map(|half| half.ok()), Some(Some(2)));
        assert!(half(Some(3)).transpose().is_some_and(|half| half.is_err()));

        // std's own, for a `Result`, is untouched
        assert_eq!(Some("7".parse::<u8>()).transpose().ok(), Some(Some(7)));

    }

    #[test]
    fn attempts_collect_into_one_attempt_that_stops_at_the_first_err() {

        let asked = std::cell::Cell::new(0);
        let half = |n: u32| -> Attempt<u32> {asked.set(asked.get() + 1); if n % 2 == 0 {Ok(n / 2)} else {Err!("{n} is odd")}};

        let all: Attempt<Vec<u32>> = [2, 4, 6].into_iter().map(half).collect();

        assert_eq!(all.ok(), Some(vec![1, 2, 3]));

        asked.set(0);

        let some: Attempt<Vec<u32>> = [2, 3, 5, 6].into_iter().map(half).collect();

        assert!(matches!(some, Err(fail) if fail.msg().contains("3 is odd")));
        assert_eq!(asked.get(), 2, "nothing after the first Err is asked for");

        let set: Attempt<std::collections::HashSet<u32>> = [2, 2, 4].into_iter().map(half).collect();

        assert_eq!(set.ok().map(|set| set.len()), Some(2));

    }

    fn fails() -> Attempt<u8> {return Err!("fails {}", 1);}

    fn propagates() -> Attempt<u8> {return Ok(fails()? + 1);}

    fn parses(input: &str) -> Attempt<u8> {return Ok(input.parse::<u8>()?);}

    fn reads() -> Attempt<Vec<u8>> {return Ok(std::fs::read("/nonexistent/util/fallible/test")?);}

    fn decodes() -> Attempt<u8> {return Ok(serde_json::from_str::<u8>("not json")?);}

    fn into_result() -> Result<u8, String> {return Result::Ok(fails()?);}

    static HERE: Place = Location::caller();

    /// Built entirely at compile time: a static message and the full 5 inline places.
    const CONST_FAIL: Fail = Fail::new("const fail", HERE, None).push_const(HERE).push_const(HERE).push_const(HERE).push_const(HERE);

    #[test]
    fn a_fail_can_be_built_in_const() {

        assert_eq!(CONST_FAIL.msg(), "const fail");
        assert_eq!(CONST_FAIL.places().len(), 5);

    }

    #[test]
    fn runtime_push_spills_past_five_in_order() {

        let mut lines = vec![];
        let mut fail = Fail::new("deep", Location::caller(), None);
        lines.push(fail.places()[0].line());

        for _ in 0..7 {

            let place = Location::caller();
            lines.push(place.line());
            fail = fail.push(place);

        }

        assert_eq!(fail.places().len(), 8);
        assert_eq!(fail.places().iter().map(|p| p.line()).collect::<Vec<_>>(), lines);

        let appended = fail.msg_append(" + more");
        assert_eq!(appended.msg(), "deep + more");

    }

    #[test]
    fn a_lone_literal_fills_its_inline_captures() {

        let name = "backup";

        assert_eq!(Fail!("{name}: not started").msg(), "backup: not started");

    }

    /// No placeholders: a `&'static str`, so the macros work in a `const`.
    const PLAIN: Fail = Fail!("plain");
    const BRACES: Fail = Fail!("a {{literal}} brace");
    const ATTEMPT: Attempt<u8> = Err!("plain attempt");

    #[test]
    fn a_lone_literal_without_placeholders_is_const() {

        assert_eq!(PLAIN.msg(), "plain");
        assert_eq!(BRACES.msg(), "a {literal} brace", "escaped braces read as `format!` would print them");
        assert_eq!(fail_of(ATTEMPT).msg(), "plain attempt");

    }

    #[test]
    fn a_lone_literal_formats_every_kind_of_placeholder() {

        let (name, queue) = ("backup", std::time::Duration::from_secs(2));

        assert_eq!(Fail!("{name}: not started within {queue:?}").msg(), "backup: not started within 2s");
        assert_eq!(Fail!("{name:>8}|{{kept}}").msg(), "  backup|{kept}");
        assert_eq!(fail_of(Err!("{name}") as Attempt<u8>).msg(), "backup");

    }

    macro_rules! Named {($T:ty) => {Fail!(concat!("not a ", stringify!($T)))};}

    /// A message built by `concat!`/`stringify!` is still a `&'static str`, so it still works in a `const`.
    const CONCAT: Fail = Named!(u32);

    #[test]
    fn a_message_can_be_built_by_concat() {

        assert_eq!(CONCAT.msg(), "not a u32");
        assert_eq!(fail_of(Err!(concat!("past what ", stringify!(i32), " holds")) as Attempt<u8>).msg(), "past what i32 holds");
        assert_eq!(Fail!(concat!("{} of ", stringify!(u8)), 3).msg(), "3 of u8", "with arguments it is a format string");
        assert_eq!(Fail!(stringify!(a + b),).msg(), "a + b");

    }

    const KIND: &str = "busy";

    #[test]
    fn a_kind_is_carried_and_changes_nothing_else() {

        const BUSY: Fail = Fail!("busy": "the routine gave way");

        fn gives_way() -> Attempt<u8> {return Err!(self::KIND: "the routine gave way to {}", "a job");}
        fn passes_on() -> Attempt<u8> {return Ok(gives_way()? + 1);}
        fn reads() -> Attempt<Vec<u8>> {return Ok(std::fs::read("/no such file/handrolled")?);}

        let (plain, kind) = (Fail!("the routine gave way"), fail_of(passes_on()));

        assert_eq!((plain.kind(), BUSY.kind(), kind.kind()), (None, Some("busy"), Some("busy")), "kept through a `?`");
        assert_eq!((kind.clone().kind(), kind.clone().msg_append("!").kind()), (Some("busy"), Some("busy")));
        assert_eq!((plain.msg(), kind.msg()), (BUSY.msg(), "the routine gave way to a job"));
        assert_eq!(Fail!("a::b {}", 1).kind(), None, "a colon inside the message is not a kind");
        assert_eq!((Fail!("late": concat!("a", "b")).kind(), Fail!("late": concat!("a", "b")).msg()), (Some("late"), "ab"));
        assert!(!kind.show().contains("busy"), "never printed: {}", kind.show());
        assert_eq!(fail_of(reads()).kind(), None, "none on a std error");

    }

    #[test]
    fn fail_stays_small() {

        assert!(std::mem::size_of::<Fail>() <= 96, "Fail is {} bytes", std::mem::size_of::<Fail>());

    }

    fn into_option() -> Option<u8> {return Some(fails()?);}

    fn fail_of<T: std::fmt::Debug>(attempt: Attempt<T>) -> Fail {

        return match attempt {

            Ok(val) => panic!("expected Err, got Ok({val:?})"),
            Err(fail) => fail,

        };

    }

    /// The function each recorded place resolves to, in order.
    fn trail(fail: &Fail) -> Vec<&'static str> {

        return fail.places().iter().map(|place| src::name(place).unwrap_or("Unknown")).collect();

    }

    #[test]
    fn err_records_message_and_origin() {

        let fail = fail_of(fails());

        assert_eq!(fail.msg(), "fails 1");
        assert_eq!(trail(&fail), ["fallible::tests::fails"]);
        assert!(fail.places()[0].file().ends_with("fallible.rs"));

    }

    #[test]
    fn question_mark_extends_trail() {

        let fail = fail_of(propagates());

        // Each `?` currently records its line twice: `branch` and `from_residual` both push.
        assert_eq!(trail(&fail), ["fallible::tests::fails", "fallible::tests::propagates", "fallible::tests::propagates"]);

    }

    #[test]
    fn foreign_errors_convert_at_the_question_mark() {

        assert_eq!(parses("7").unwrap(), 7);

        let parse = fail_of(parses("x"));
        assert!(parse.msg().contains("InvalidDigit"), "{}", parse.msg());
        assert_eq!(trail(&parse), ["fallible::tests::parses"]);

        assert!(fail_of(reads()).msg().contains("NotFound"));
        assert_eq!(trail(&fail_of(decodes())), ["fallible::tests::decodes"]);

    }

    #[test]
    fn ext_result_wraps_std_results() {

        assert_eq!("5".parse::<u8>().as_attempt().unwrap(), 5);
        assert_eq!("5".parse::<u8>().as_attempt().append_msg("unused").unwrap(), 5);

        let fail = fail_of("x".parse::<u8>().as_attempt().append_msg("while reading the count"));
        assert!(fail.msg().ends_with("\nwhile reading the count\n"), "on its own line: {:?}", fail.msg());
        assert_eq!(trail(&fail), ["fallible::tests::ext_result_wraps_std_results"]);

        let fail = fail_of("x".parse::<u8>().as_attempt().append_path("/tmp/count"));
        assert!(fail.msg().contains("\nPath: /tmp/count"), "on its own line, not run on from the error: {:?}", fail.msg());

    }

    #[test]
    fn attempt_combinators() {

        assert!(Attempt::Ok(1).is_ok() && fails().is_err());

        assert_eq!(Attempt::Ok(2).map(|x| x * 2).unwrap(), 4);
        assert_eq!(Attempt::Ok(2).and_then(|x| Attempt::Ok(x + 1)).unwrap(), 3);
        assert!(Attempt::Ok(2).and_then(|_| fails()).is_err());

        assert_eq!(Attempt::Ok(2).ok(), Some(2));
        assert_eq!(fails().ok(), None);
        assert_eq!(fails().unwrap_or(9), 9);
        assert_eq!(fails().unwrap_or_default(), 0);
        assert_eq!(fails().map_err(|fail| fail.msg_take()), Result::Err("fails 1".to_string()));

        assert_eq!(Attempt::Ok(Attempt::Ok(5)).flatten().unwrap(), 5);
        assert_eq!(Attempt::Ok(Result::<u8, Fail>::Ok(6)).flatten().unwrap(), 6);
        assert!(Attempt::Ok(fails()).flatten().is_err());

        assert_eq!(Attempt::<u8>::default().unwrap(), 0);
        assert_eq!(format!("{:?}", Attempt::Ok(3)), "Attempt::Ok(3)");

        let original = fails();
        let copy = original.clone();
        assert_eq!(fail_of(copy).msg(), fail_of(original).msg());

    }

    #[test]
    fn question_mark_into_result_and_option() {

        let Result::Err(shown) = into_result() else {panic!("expected Err")};
        assert!(shown.starts_with("fails 1\n"), "{shown}");
        assert!(shown.contains("At: fallible::tests::into_result"), "{shown}");

        assert_eq!(into_option(), None);

    }

    #[test]
    fn show_names_every_function_on_the_trail() {

        let shown = fail_of(propagates()).show();

        assert!(shown.starts_with("fails 1\n"));
        assert!(shown.contains("0. File: src/fallible.rs"), "{shown}");
        assert!(shown.contains("At: fallible::tests::fails"), "{shown}");
        assert!(shown.contains("At: fallible::tests::propagates"), "{shown}");

    }

    #[test]
    #[should_panic(expected = "fails 1")]
    fn unwrap_panics_with_the_trail() {fails().unwrap();}

    #[test]
    fn eprint_hook_receives_the_fail() {

        static SEEN: AtomicUsize = AtomicUsize::new(0);

        // The hook is a process-wide OnceLock, so this is the only test that may set it.
        Fail::set_fn_eprint(|fail| {SEEN.store(fail.places().len(), Ordering::SeqCst); return fail;});

        assert_eq!(fails().eprint(), None);

        // Origin plus the eprint call itself.
        assert_eq!(SEEN.load(Ordering::SeqCst), 2);

    }

}
