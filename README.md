# handrolled

A personal toolkit (my baby) of Rust building blocks: traceable errors, typed paths, lazy state, locks, borrowed collections and unit-typed maths. Nightly only - Livin on the edge.
Doesn't currently depend on rayon. But I do depend on rayon emotionally.

Next to no dependencies. Everything else is rolled by hand.

## Install

```toml
[dependencies]
handrolled = "0.1"
```

To follow the latest work, point at the repository instead:

```toml
[dependencies]
handrolled = { git = "https://github.com/PepperedTwit/handrolled.git" }
```

Want a shorter name in your code? `util = { package = "handrolled", version = "0.1" }` lets you write `util::` instead.

## Nightly

This needs a nightly compiler. It leans on unstable features, mainly const traits and the `Try` trait, and a crate that calls the const parts needs `#![feature(const_trait_impl)]` itself.

## Platforms

Built and tested on Linux. It compiles for macOS and Windows, but isn't tested there. `TmpPath::create` is Linux only, and the local time is read on Unix only.

## What's inside

- **Errors:** `Attempt<T>` and `Fail`, with `Err!`, `Fail!` and `Panic!`. Every `?` records where it passed, so a failure shows its trail. A failure can carry a kind for a caller to tell it by.
- **Paths, args and menus:** typed paths, file operations through `as_io()`, and the small things a command-line tool needs.
- **Lazy state:** `LazyFile`, `LazyStruct`, `LazyLockStruct` and `LazyMut`, for statics that load from a file on first use and can write themselves back.
- **Locks:** `MuVar`, a mutex bonded to a condvar, and `MuVarPause`, which adds pause and close; guards that narrow to one part of a value or save it when they drop.
- **Collections:** `BrwVec`, `BrwDeque`, `BrwMap` and `BrwSet`, scratch collections of references that keep their capacity between uses; `AppendVec` and `AppendMap`, which say what changed since a checkpoint, and can be kept in a file that is only ever added to.
- **Maths:** number traits, unit-typed `Metric` values that convert between scales, with `Exact` for whole counts; simple geometry; and `as_math()` for the mean, the median and their kin, and for the float functions std can't call in a `const`.
- **Time:** `Moment`, `Date` and `Offset`, a small calendar rolled by hand, and `TimeInterval`, a stretch of either clock.
- **Control:** `Service` keeps work running on its own thread, `LeaseLock` records who holds something, a scheduler keeps its events in a file across restarts, and rules read from a file decide what is allowed and say why.
- **Macros:** `Log!`, `Concat!`, `ListedEnum!` and `ConstIter!`, a `for` loop that works in `const fn`.

## Stability

It's a toolbox I reshape as I go, so expect breaking changes between versions. Pin one.

## Licence

MIT
