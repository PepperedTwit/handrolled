//! `hr`: tools for any Rust project, run from its folder. `hr api` lists what a crate declares, read off its files as they stand, so it
//! answers for a tree that does not compile and for a crate that has never heard of `handrolled`.
//! Install: `cargo install --git https://github.com/PepperedTwit/handrolled handrolled_api`.

use handrolled_api::Ask;
use handrolled_api::scan::*;
use serde_json::Value;
use std::collections::*;
use std::path::*;
use std::process::{Command, ExitCode, Stdio};
use syn::Meta;

const USAGE: &str = "hr api [folder | file.rs... | dependency] [filter]... [--all] [--json] [--features a,b] [--any-cfg]
  With nothing named it reads the crate in this folder and those it builds on that are not from a registry: your own. A folder with a
  `src/` is read as a crate; any other folder, or files, as loose files. A dependency is one of this project's, by its package name.
  A filter is text the line must have, in any case. --all adds what a crate keeps to itself, each marked; --json prints an object a line.
  What a `#[cfg(..)]` leaves out of a build of this project on this machine is left out here: --features turns more of the first
  crate's on, and --any-cfg shows everything, each with the conditions it stands under.";

/// What cargo says of the project in a folder: its packages, where each is, and the features each is built with.
struct Project {told: Value}
/// One crate or set of files read, with the features its `#[cfg]`s are to be judged by, when cargo knows of it.
struct Read {table: Table, features: Option<Vec<String>>}
/// What a build would be told: the features of the crate at hand and what `rustc --print cfg` says of this machine.
#[derive(Clone, Copy)]
struct Built<'b> {features: Option<&'b [String]>, machine: &'b HashSet<String>}

fn main() -> ExitCode {

    let args: Vec<String> = std::env::args().skip(1).collect();
    let refuse = |why: String| -> ExitCode {eprintln!("{why}"); ExitCode::FAILURE};

    // `api` is the one tool there is so far
    if args.first().map(String::as_str) != Some("api") {return refuse(USAGE.to_string());}

    let args = &args[1..];

    // its own two flags first: the rest is the listing's to read
    let any = args.iter().any(|word| word == "--any-cfg");
    let more: Vec<String> = args.iter().position(|word| word == "--features").and_then(|at| args.get(at + 1)).map_or(Vec::new(), |list| list.split(',').map(str::to_string).collect());
    let words: Vec<String> = args.iter().enumerate().filter(|(at, word)| *word != "--any-cfg" && *word != "--features" && !(*at > 0 && args[at - 1] == "--features")).map(|(_, word)| word.clone()).collect();

    let mut ask = Ask::read(&words);
    let mut reads = match Read::all(&mut ask) {Ok(reads) => reads, Err(why) => return refuse(why)};

    if let Some(first) = reads.first_mut() && !more.is_empty() {first.features.get_or_insert_default().extend(more);}

    for why in reads.iter().flat_map(|read| &read.table.unread) {eprintln!("hr: not read: {why}");}

    // what `rustc --print cfg` says of this machine, a line each (`unix`, `target_os="linux"`): nothing when it can't be asked
    let machine: HashSet<String> = Command::new(std::env::var("RUSTC")
        .unwrap_or("rustc".to_string()))
        .args(["--print", "cfg"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .map_or(HashSet::new(), |told| String::from_utf8_lossy(&told.stdout).lines().map(str::to_string).collect());
    
    let items = reads.iter().flat_map(|read| {

        let built = Built {features: read.features.as_deref(), machine: &machine};

        read.table.files.iter().flat_map(move |rows| rows.items.iter().filter_map(move |row| {

            let mut item = row.item(&read.table.package, &rows.file);

            // what a build would leave out is left out; what it would keep says no more of its conditions; what can't be told keeps them
            if !any {match built.all(item.cfgs) {Some(false) => return None, Some(true) => item.cfgs = &[], None => {}}}

            return Some(item);

        }))

    });

    return match ask.print(items) {

        Ok(0) => refuse(format!("hr: nothing has all of {:?}", ask.filters)),
        Ok(_) => ExitCode::SUCCESS,
        Err(why) => refuse(format!("hr: {why}")),

    };

}

impl Read {

    /// Takes from the filters the leading words that are paths, or failing any a first word that is a dependency of the project here, and reads those;
    /// with nothing named, the crate here and its own.
    pub fn all(ask: &mut Ask) -> Result<Vec<Read>,String> {

        let here = Project::read(Path::new("."));
        let paths = ask.filters.iter().take_while(|word| Path::new(word).exists()).count();
        let mut places: Vec<PathBuf> = ask.filters.drain(..paths).map(PathBuf::from).collect();

        if places.is_empty() && let Some(folder) = ask.filters.first().and_then(|word: &&str| 
            
            here.as_ref()?.packages().find(|package| package["name"].as_str().is_some_and(|known| known.replace('-', "_") == word.replace('-', "_"))).and_then(Project::home)
        
        ) {

            ask.filters.remove(0);
            places.push(folder);

        }

        // a folder that is not a crate is only searched for files when it is asked for
        if places.is_empty() {

            if !Path::new("src").is_dir() {return Err("hr: this folder is not a crate (it has no `src/`): name a folder or files".to_string());}

            places.push(PathBuf::from("."));

            // and the other packages of the project that do not come from a registry: the ones whose code is yours to change
            let this = Path::new(".").canonicalize().ok();
            let yours = here.iter().flat_map(|here| here.packages()).filter(|package| package["source"].as_str().is_none_or(|source| !source.starts_with("registry+")));

            places.extend(yours.filter_map(Project::home).filter(|home| home.canonicalize().ok() != this));

        }

        // each to be read: its name, its crate folder or else its files, and the features it is judged by
        let (mut jobs, mut alone): (Vec<(String, Option<PathBuf>, Vec<PathBuf>, Option<Vec<String>>)>, Vec<PathBuf>) = (Vec::new(), Vec::new());

        for place in &places {

            if place.is_file() {alone.push(place.clone()); continue;}

            // `src` itself stands for the crate it is the `src/` of
            let root = if place.join("src").is_dir() {place.clone()} else if place.file_name().is_some_and(|name| name == "src") && place.join("../Cargo.toml").is_file() {place.join("..")} else {

                let mut files = Vec::new();

                Read::gather(place, &mut files)?;
                jobs.push((Read::named(place), None, files, None));

                continue;

            };

            // as this project builds it, or else as it builds by itself
            let features = here.as_ref().and_then(|here| here.features(&root)).or_else(|| Project::read(&root)?.features(&root));

            // the crate's name as its `Cargo.toml` gives it, or else its folder's
            let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
            let package = manifest.split("[package]").nth(1).and_then(|package| package.lines().find_map(|line| line.trim().strip_prefix("name")?.trim_start().strip_prefix('=')?.trim().strip_prefix('"')?.split('"').next()));

            jobs.push((package.map_or_else(|| Read::named(&root), str::to_string), Some(root), Vec::new(), features));

        }

        if !alone.is_empty() {jobs.push(("files".to_string(), None, alone, None));}

        // A thread a crate: nearly all of a query is the parsing (measured 2026-12-16), and one crate's has nothing to do with another's.
        return std::thread::scope(|scope| {

            let reading: Vec<_> = jobs.into_iter().map(|(name, root, files, features)| scope.spawn(move || {

                let target = match &root {Some(root) => Target::Crate(root), None => Target::Files(&files)};

                return Table::read(name, target, true, true).map(|table| Read {table, features});

            })).collect();

            return reading.into_iter().map(|read| read.join().unwrap_or_else(|_| Err("hr: a crate could not be read".to_string()))).collect();

        });

    }

    fn gather(dir: &Path, into: &mut Vec<PathBuf>) -> Result<(),String> {

        for entry in std::fs::read_dir(dir).map_err(|why| format!("hr: {}: {why}", dir.display()))? {

            let path = entry.map_err(|why| format!("hr: {}: {why}", dir.display()))?.path();
            let path = path.strip_prefix(".").map(Path::to_path_buf).unwrap_or(path);

            // a folder inside that can't be opened is passed over: only the one asked for has to be readable
            if path.is_dir() {if !path.ends_with("target") && !path.ends_with(".git") {let _ = Read::gather(&path, into);}} else if path.extension().is_some_and(|ext| ext == "rs") {into.push(path);}

        }

        return Ok(());

    }

    /// A folder's own name, found through the file system when it is given as `.` or `..`.
    fn named(folder: &Path) -> String {

        let whole = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());

        return whole.file_name().map_or("files".to_string(), |name| name.to_string_lossy().to_string());

    }

}

impl Project {

    pub fn read(folder: &Path) -> Option<Project> {

        let told = Command::new(std::env::var("CARGO").unwrap_or("cargo".to_string())).args(["metadata", "--format-version", "1"]).current_dir(folder).stderr(Stdio::null()).output().ok()?;

        return Some(Project {told: serde_json::from_slice(&told.stdout).ok()?});

    }

    pub fn packages(&self) -> impl Iterator<Item = &Value> {return self.told["packages"].as_array().into_iter().flatten();}

    pub fn home(package: &Value) -> Option<PathBuf> {return Path::new(package["manifest_path"].as_str()?).parent().map(Path::to_path_buf);}

    /// The features the crate in `root` is built with in this project, if it is one of its packages.
    pub fn features(&self, root: &Path) -> Option<Vec<String>> {

        let root = root.canonicalize().ok()?;
        let id = self.packages().find(|package| Project::home(package).and_then(|home| home.canonicalize().ok()).is_some_and(|home| home == root))?["id"].as_str()?;
        let node = self.told["resolve"]["nodes"].as_array()?.iter().find(|node| node["id"].as_str() == Some(id))?;

        return Some(node["features"].as_array()?.iter().filter_map(|feature| feature.as_str().map(str::to_string)).collect());

    }

}

impl Built<'_> {

    /// Whether every one of these `cfg(..)`s holds; nothing when one can't be told and none is known to fail.
    pub fn all(&self, cfgs: &[String]) -> Option<bool> {

        let each: Vec<Option<bool>> = cfgs.iter().map(|cfg| self.holds(&syn::parse_str::<Meta>(cfg).ok()?)).collect();

        return if each.contains(&Some(false)) {Some(false)} else if each.contains(&None) {None} else {Some(true)};

    }

    fn holds(&self, meta: &Meta) -> Option<bool> {

        return match meta {

            // what is listed is the crate as it is used, never as it is tested
            Meta::Path(path) if path.is_ident("test") => Some(false),
            Meta::Path(path) => (!self.machine.is_empty()).then_some(self.machine.contains(&path.get_ident()?.to_string())),

            Meta::NameValue(pair) => {

                let syn::Expr::Lit(syn::ExprLit {lit: syn::Lit::Str(value), ..}) = &pair.value else {return None};

                if pair.path.is_ident("feature") {return self.features.map(|features| features.contains(&value.value()));}

                (!self.machine.is_empty()).then_some(self.machine.contains(&format!("{}=\"{}\"", pair.path.get_ident()?, value.value())))

            },

            Meta::List(list) => {

                let inner: Vec<Option<bool>> = list.parse_args_with(syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated).ok()?.iter().map(|inner| self.holds(inner)).collect();

                match list.path.get_ident()?.to_string().as_str() {

                    "cfg" | "all" => if inner.contains(&Some(false)) {Some(false)} else if inner.contains(&None) {None} else {Some(true)},
                    "any" => if inner.contains(&Some(true)) {Some(true)} else if inner.contains(&None) {None} else {Some(false)},
                    "not" => inner.first().copied().flatten().map(|held| !held),
                    _ => None,

                }

            },

        };

    }

}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn a_cfg_is_judged_by_the_features_and_the_machine() {

        let machine: HashSet<String> = ["unix", "target_os=\"linux\""].iter().map(|word| word.to_string()).collect();
        let features = ["a".to_string()];
        let known = Built {features: Some(&features), machine: &machine};
        let held = |built: Built, cfg: &str| built.all(&[cfg.to_string()]);

        assert_eq!((held(known, "cfg(unix)"), held(known, "cfg(not(unix))"), held(known, "cfg(windows)"), held(known, "cfg(target_os = \"linux\")")), (Some(true), Some(false), Some(false), Some(true)));
        assert_eq!((held(known, "cfg(feature = \"a\")"), held(known, "cfg(feature = \"b\")"), held(known, "cfg(test)")), (Some(true), Some(false), Some(false)));
        assert_eq!((held(known, "cfg(any(feature = \"b\", unix))"), held(known, "cfg(all(unix, feature = \"b\"))"), held(known, "cfg(not(any(test, windows)))")), (Some(true), Some(false), Some(true)));
        assert_eq!((known.all(&[]), known.all(&["cfg(unix)".to_string(), "cfg(feature = \"b\")".to_string()])), (Some(true), Some(false)));

        // features nobody told: only what does not turn on them can be said
        let unknown = Built {features: None, machine: &machine};

        assert_eq!((held(unknown, "cfg(feature = \"a\")"), held(unknown, "cfg(any(unix, feature = \"a\"))"), held(unknown, "cfg(all(unix, feature = \"a\"))"), held(unknown, "cfg(all(windows, feature = \"a\"))")), (None, Some(true), None, Some(false)));

    }

}
