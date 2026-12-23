# handrolled

A personal toolkit (my baby) of Rust building blocks: traceable errors, typed paths, lazy state, locks, borrowed collections and unit-typed maths. Nightly only - Livin on the edge.
Doesn't currently depend on rayon. But I do depend on rayon emotionally.

Next to no dependencies. Everything else is rolled by hand.

## Install

```toml
[dependencies]
handrolled = "0.6"
```

To follow the latest work, point at the repository instead:

```toml
[dependencies]
handrolled = { git = "https://github.com/PepperedTwit/handrolled.git" }
```

Want a shorter name in your code? `util = { package = "handrolled", version = "0.6" }` lets you write `util::` instead.

## Nightly

This needs a nightly compiler. It leans on unstable features, mainly const traits and the `Try` trait, and a crate that calls the const parts needs `#![feature(const_trait_impl)]` itself.

## Platforms

Built and tested on Linux. It compiles for macOS and Windows, but isn't tested there. `TmpPath::create` is Linux only, and the local time is read on Unix only.

## What's inside

- **Errors:** `Attempt<T>` and `Fail`, with `Err!`, `Fail!` and `Panic!`. Every `?` records where it passed, so a failure shows its trail. A failure can carry a kind for a caller to tell it by.
- **Paths, args and menus:** typed paths, file operations through `as_io()`, and the small things a command-line tool needs.
- **Strings** (`handrolled::str`): `ConstStr`, a text that can be made, held and compared in a `const`, with `StaticStr` for one that lives for the program and `find()` for comparisons that overlook case, spaces or punctuation.
- **Lazy state:** `LazyFile`, `LazyStruct`, `LazyLockStruct` and `LazyMut`, for statics that load from a file on first use and can write themselves back; `LazyLive`, read again when its file changes and changed through `change`.
- **Locks:** `MuVar`, a mutex bonded to a condvar, and `MuVarPause`, which adds pause, interrupt and close, its waits saying how they ended (`Waited`); `Sleeper`, a sleep that can be cut short; guards that narrow to one part of a value or save it when they drop; `PathLock`, a lock between processes on a file.
- **Collections:** `BrwVec`, `BrwDeque`, `BrwMap` and `BrwSet`, scratch collections of references that keep their capacity between uses; `AppendVec` and `AppendMap`, which say what changed since a checkpoint, and can be kept in a file that is only ever added to.
- **Maths:** number traits, unit-typed `Metric` values that convert between scales, with `Exact` for whole counts; points, rectangles and circles in any number of dimensions (two unless said), a point saved as the list of its parts; and `as_math()` for the mean, the median and their kin, and for the float functions std can't call in a `const`.
- **Time:** `Moment`, `Date` and `Offset`, a small calendar rolled by hand, and `TimeInterval`, a stretch of either clock.
- **Control:** `Service` keeps work running on its own thread, `LeaseLock` records who holds something, a scheduler keeps its events in a file across restarts and lets one pushed urgent end the sleep of a lower one running, which is then run again, or `remove` take one off as it runs, and rules read from a file decide what is allowed and say why.
- **`hr`:** a program that lists what a crate declares, each item with its signature, doc line and place, read off the files as they stand, so it also answers for a tree that doesn't compile and for a crate that doesn't use this one. `cargo install --git https://github.com/PepperedTwit/handrolled handrolled_api`, then from any project `hr api [folder | files | dependency] [filter]... [--all] [--json]`: with nothing named it reads the crate there and the ones it builds on that are yours, this one among them.
- **Macros:** `Log!`, `Concat!`, `ListedEnum!` and `ConstIter!`, a `for` loop that works in `const fn`.

## Yet to come

- **A cache for `hr`.** Nearly all of a query's time is parsing, so a crate whose files haven't changed could be loaded from a saved table instead of read again: one table a crate, kept in the user's cache folder and checked against a hash of the crate's files. It isn't built. With a thread a crate, the largest project this has been run on (2.9 MB of source over five crates) answers in about 0.6 s, most of it one 1 MB file, and that is fast enough for now.

## Stability

It's a toolbox I reshape as I go, so expect breaking changes between versions. Pin one.

## Licence

MIT
