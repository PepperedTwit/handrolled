//! What a Rust crate declares, as a listing read off its source files as they stand: `Item` is one line of it, `Ask` what to keep and
//! how to print it, and `scan` the reading. The `hr` program runs it on any project; `handrolled`'s macros use the scan for the function
//! names a `Fail` shows.

/// One thing a crate declares. `public` is what it offers: `pub`, and in no private module but one a `pub use` brings it out of; `vis` is
/// the visibility as written, nothing where there is none. A method names its type in `of`, as does a trait's impl (kind `"impl"`).
/// `cfgs` are the `#[cfg(..)]`s it stands under where no build has decided them: read off the files, never from a build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item<'a> {

    pub package: &'a str, pub mods: &'a str, pub kind: &'a str, pub name: &'a str, pub of: &'a str,
    pub sig: &'a str, pub doc: &'a str, pub vis: &'a str, pub public: bool, pub file: &'a str, pub line: usize,
    pub cfgs: &'a [String],

}
/// `[filter]... [--all] [--json]`: a filter is text an item's line must have, in any case; `--all` keeps what a crate does not offer too.
#[derive(Debug, Clone)]
pub struct Ask<'a> {pub filters: Vec<&'a str>, pub all: bool, pub json: bool}

pub mod scan {

    //! Reading a crate off its files: it finds them, parses them, walks every item outside a function body and works out what can be reached
    //! from outside, giving for each file its function names by line and the rows of the listing. `handrolled`'s macros run it as a crate
    //! compiles; the `hr` program runs it on the files as they stand.

    use std::collections::*;
    use std::path::*;
    use disk::*;
    use parse::*;

    /// `unread` are the files that did not parse, each with why.
    pub struct Table {pub package: String, pub files: Vec<Rows>, pub unread: Vec<String>}
    /// `inside` is whether the crate's root reaches the file through its `mod`s.
    pub struct Rows {pub file: String, pub fns: Vec<Traced>, pub items: Vec<Listed>, pub inside: bool}
    /// What to read: a crate's folder, for its `src/` and what its roots declare, or files by themselves, each a module of its own name.
    pub enum Target<'p> {Crate(&'p Path), Files(&'p [PathBuf])}
    pub struct Traced {pub line: usize, pub name: String}
    pub struct Listed {

        pub mods: String, pub kind: &'static str, pub name: String, pub of: String, pub sig: String, pub doc: String,
        pub vis: String, pub public: bool, pub line: usize, pub cfgs: Vec<String>, pub owner: Owner,

    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Owner {Module, Type, Trait}

    impl Listed {

        /// The row as an item of the listing, of this package and file.
        pub fn item<'a>(&'a self, package: &'a str, file: &'a str) -> crate::Item<'a> {

            return crate::Item {

                package, mods: &self.mods, kind: self.kind, name: &self.name, of: &self.of, sig: &self.sig, doc: &self.doc,
                vis: &self.vis, public: self.public, file, line: self.line, cfgs: &self.cfgs,

            };

        }

    }

    mod table {

        use super::*;

        impl Table {

            /// `api` asks for the rows of the listing beside the function names; `sweep` gives them to files no root reaches too, which a compiled table leaves out.
            pub fn read(package: String, target: Target, api: bool, sweep: bool) -> Result<Table,String> {

                let _fallback = parse::Fallback::force();
                let texts = disk::texts(target)?;
                let (parsed, unread) = parse::all(&texts);
                let (mut files, rooted) = walk::rows(&parsed, api, sweep);
                reach::mark(&mut files, rooted);
                return Ok(Table {package, files, unread});

            }

        }

    }

    /// Finds and reads the files; owns the text and the slicing of it by line and column.
    mod disk {

        use super::*;

        pub(crate) struct Text {pub file: String, chars: Vec<char>, starts: Vec<usize>}

        /// Every `.rs` under the crate's `src/`, or the files given, sorted by name (the library searches on that order): a crate's are named from its folder, `src/a.rs`.
        pub(super) fn texts(target: super::Target) -> Result<Vec<Text>,String> {

            let (root, mut paths) = match target {super::Target::Crate(root) => (root.to_path_buf(), Vec::new()), super::Target::Files(files) => (PathBuf::new(), files.to_vec())};
            if paths.is_empty() {gather(&root.join("src"), &mut paths)?;}
            let mut texts = paths.iter().map(|path| Text::read(&root, path)).collect::<Result<Vec<Text>,String>>()?;
            texts.sort_by(|a, b| a.file.cmp(&b.file));
            texts.dedup_by(|a, b| a.file == b.file);
            return Ok(texts);

        }

        fn gather(dir: &Path, into: &mut Vec<PathBuf>) -> Result<(),String> {

            let entries = std::fs::read_dir(dir).map_err(|why| format!("{}: {why}", dir.display()))?;
            for entry in entries {

                let path = entry.map_err(|why| format!("{}: {why}", dir.display()))?.path();
                if path.is_dir() {gather(&path, into)?;}
                else if path.extension().is_some_and(|ext| ext == "rs") {into.push(path);}

            }
            return Ok(());

        }

        mod text {

            use super::Text;
            use proc_macro2::LineColumn;
            use std::path::Path;

            impl Text {

                pub(in super::super) fn read(root: &Path, path: &Path) -> Result<Text,String> {

                    let file = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
                    let source = std::fs::read_to_string(path).map_err(|why| format!("{file}: {why}"))?;
                    // syn::parse_file drops a byte order mark before it counts columns.
                    let chars: Vec<char> = source.strip_prefix('\u{feff}').unwrap_or(&source).chars().collect();
                    let mut starts = vec![0];
                    starts.extend(chars.iter().enumerate().filter(|(_, c)| **c == '\n').map(|(at, _)| at + 1));
                    return Ok(Text {file, chars, starts});

                }

                pub fn source(&self) -> String {return self.chars.iter().collect();}

                /// The source between two positions, whitespace squeezed to single spaces.
                pub fn cut(&self, from: LineColumn, to: LineColumn) -> String {

                    let (from, to) = (self.at(from), self.at(to));
                    if from >= to {return String::new();}
                    let raw: String = self.chars[from..to].iter().collect();
                    return raw.split_whitespace().collect::<Vec<&str>>().join(" ");

                }

                // LineColumn's line is 1-based and its column is a 0-based count of chars, not bytes.
                fn at(&self, place: LineColumn) -> usize {

                    let start = self.starts.get(place.line.saturating_sub(1)).copied().unwrap_or(self.chars.len());
                    return (start + place.column).min(self.chars.len());

                }

            }

        }

    }

    /// Turns text into syntax trees whose spans have lines; knows what syn cannot read.
    mod parse {

        use super::*;
        use proc_macro2::LineColumn;

        pub(super) struct Fallback;
        pub(super) struct Parsed<'t> {pub text: &'t Text, pub ast: syn::File}
        /// A `const trait` or `const impl` read again without its `const`, which stood at `from`.
        pub(super) struct Mended {pub from: LineColumn, pub item: syn::Item}

        /// What parsed, in the order given, and why each of the rest did not.
        pub(super) fn all<'t>(texts: &'t [Text]) -> (Vec<Parsed<'t>>, Vec<String>) {

            let (mut parsed, mut unread) = (Vec::new(), Vec::new());
            for text in texts {match Parsed::read(text) {Ok(read) => parsed.push(read), Err(why) => unread.push(why)}}
            return (parsed, unread);

        }

        mod fallback {

            use super::Fallback;

            impl Fallback {

                // Under the compiler's proc_macro a parsed string's spans carry no lines; proc-macro2's own implementation keeps them.
                pub fn force() -> Fallback {proc_macro2::fallback::force(); return Fallback;}

            }

            impl Drop for Fallback {

                fn drop(&mut self) {proc_macro2::fallback::unforce();}

            }

        }

        mod parsed {

            use super::{Parsed, Text};

            impl<'t> Parsed<'t> {

                pub(in super::super) fn read(text: &'t Text) -> Result<Parsed<'t>,String> {

                    return match syn::parse_file(&text.source()) {

                        Ok(ast) => Ok(Parsed {text, ast}),
                        Err(why) => Err(format!("{}:{}: {why}", text.file, why.span().start().line)),

                    };

                }

            }

        }

        mod mended {

            use super::Mended;
            use proc_macro2::{TokenStream, TokenTree};

            impl Mended {

                // syn 3.0.6 gives `const trait` and `const impl` back as Item::Verbatim; parsing the same tokens minus that word keeps every span on the source.
                pub fn of(tokens: &TokenStream) -> Option<Mended> {

                    let (mut from, mut kept) = (None, Vec::new());
                    let mut trees = tokens.clone().into_iter().peekable();
                    while let Some(tree) = trees.next() {

                        if from.is_none() && let TokenTree::Ident(word) = &tree && *word == "const"
                            && let Some(TokenTree::Ident(next)) = trees.peek() && (*next == "trait" || *next == "impl") {

                            from = Some(word.span().start());
                            continue;

                        }
                        kept.push(tree);

                    }
                    let (from, item) = (from?, syn::parse2::<syn::Item>(kept.into_iter().collect()).ok()?);
                    return matches!(item, syn::Item::Trait(_) | syn::Item::Impl(_)).then_some(Mended {from, item});

                }

            }

        }

    }

    /// One pass over every item outside a function body, giving both kinds of row for each file.
    mod walk {

        use super::*;
        use proc_macro2::*;
        use syn::spanned::Spanned;
        use syn::*;

        /// `inside` is whether what is being walked is reached from the crate's root.
        struct Walk<'t> {files: &'t [Parsed<'t>], rows: Vec<Rows>, done: Vec<bool>, inside: bool}
        /// Where the walk stands: `listed` is false wherever API rows are not wanted (api off, tests, hidden, the program beside a library).
        #[derive(Clone)]
        struct Scope<'t> {at: usize, sig: Sig<'t>, mods: Vec<String>, dir: String, cfgs: Vec<String>, listed: bool}
        /// What an item's attributes say.
        struct Notes {hidden: bool, exported: bool, cfgs: Vec<String>, doc: String}
        /// Signatures as the source wrote them.
        #[derive(Clone, Copy)]
        struct Sig<'t> {text: &'t Text}

        /// The library root first, so that a file both roots declare is the library's; then the program; then files no `mod` names. Also whether there was a root at all.
        pub(super) fn rows(files: &[Parsed], api: bool, sweep: bool) -> (Vec<Rows>, bool) {

            let rows = files.iter().map(|file| Rows {file: file.text.file.clone(), fns: Vec::new(), items: Vec::new(), inside: false}).collect();
            let mut walk = Walk {files, rows, done: vec![false; files.len()], inside: true};
            let (lib, main) = (walk.index("src/lib.rs"), walk.index("src/main.rs"));
            if let Some(at) = lib {walk.file(at, &[], api);}
            walk.inside = lib.is_none();
            if let Some(at) = main {walk.file(at, &[], api && (lib.is_none() || sweep));}
            walk.inside = false;
            for at in 0..files.len() {walk.file(at, &[], api && sweep);}
            for rows in &mut walk.rows {

                rows.fns.sort_by_key(|traced| traced.line);
                rows.items.sort_by_key(|listed| listed.line);

            }
            return (walk.rows, lib.is_some() || main.is_some());

        }

        mod walker {

            use super::*;

            impl<'t> Walk<'t> {

                pub(in super::super) fn index(&self, file: &str) -> Option<usize> {return self.files.binary_search_by(|parsed| parsed.text.file.as_str().cmp(file)).ok();}

                pub(in super::super) fn file(&mut self, at: usize, cfgs: &[String], listed: bool) {

                    if std::mem::replace(&mut self.done[at], true) {return;}
                    self.rows[at].inside = self.inside;
                    let parsed = &self.files[at];
                    let scope = Scope::of(at, parsed.text, cfgs, listed);
                    let scope = scope.under(&Notes::read(&scope.sig, &parsed.ast.attrs));
                    for item in &parsed.ast.items {self.item(item, &scope);}

                }

                fn item(&mut self, item: &Item, scope: &Scope<'t>) {

                    let sig = &scope.sig;
                    match item {

                        Item::Fn(f) => {

                            self.trace(scope, None, &f.sig);
                            self.list(scope, &sig.notes(&f.attrs), Listed {vis: sig.vis(&f.vis), sig: sig.function(&f.sig, None), ..scope.item("fn", &f.sig.ident)});

                        }
                        Item::Struct(s) => {

                            let text = format!("{}{}", sig.head(s.struct_token.span.start(), &s.ident, &s.generics), sig.fields(&s.fields));
                            self.list(scope, &sig.notes(&s.attrs), Listed {vis: sig.vis(&s.vis), sig: text, ..scope.item("struct", &s.ident)});

                        }
                        Item::Union(u) => {

                            let text = format!("{}{}", sig.head(u.union_token.span.start(), &u.ident, &u.generics), sig.record(&u.fields));
                            self.list(scope, &sig.notes(&u.attrs), Listed {vis: sig.vis(&u.vis), sig: text, ..scope.item("union", &u.ident)});

                        }
                        Item::Enum(e) => {

                            let names: Vec<String> = e.variants.iter().map(|variant| variant.ident.to_string()).collect();
                            let text = format!("{} {{{}}}", sig.head(e.enum_token.span.start(), &e.ident, &e.generics), names.join(", "));
                            self.list(scope, &sig.notes(&e.attrs), Listed {vis: sig.vis(&e.vis), sig: text, ..scope.item("enum", &e.ident)});

                        }
                        Item::Const(c) => {

                            let text = sig.named(c.const_token.span.start(), &c.ident, c.ty.span().end(), None);
                            self.list(scope, &sig.notes(&c.attrs), Listed {vis: sig.vis(&c.vis), sig: text, ..scope.item("const", &c.ident)});

                        }
                        Item::Static(s) => {

                            let text = sig.named(s.static_token.span.start(), &s.ident, s.ty.span().end(), None);
                            self.list(scope, &sig.notes(&s.attrs), Listed {vis: sig.vis(&s.vis), sig: text, ..scope.item("static", &s.ident)});

                        }
                        Item::Type(t) => {

                            let text = sig.named(t.type_token.span.start(), &t.ident, t.semi_token.span.start(), None);
                            self.list(scope, &sig.notes(&t.attrs), Listed {vis: sig.vis(&t.vis), sig: text, ..scope.item("type", &t.ident)});

                        }
                        Item::TraitAlias(a) => {

                            let text = sig.named(a.trait_token.span.start(), &a.ident, a.semi_token.span.start(), None);
                            self.list(scope, &sig.notes(&a.attrs), Listed {vis: sig.vis(&a.vis), sig: text, ..scope.item("trait", &a.ident)});

                        }
                        Item::Use(u) => if !matches!(u.vis, Visibility::Inherited) {

                            let row = scope.row("use", Sig::imported(&u.tree, "*"), u.use_token.span.start().line);
                            self.list(scope, &sig.notes(&u.attrs), Listed {vis: sig.vis(&u.vis), sig: sig.import(u), ..row});

                        },
                        Item::Macro(m) => if let Some(name) = &m.ident && m.mac.path.is_ident("macro_rules") {

                            let notes = sig.notes(&m.attrs);
                            let vis = if notes.exported {"pub".to_string()} else {String::new()};
                            self.list(scope, &notes, Listed {vis, sig: format!("macro {name}! {}", sig.arms(&m.mac)), ..scope.item("macro", name)});

                        },
                        Item::ForeignMod(block) => {

                            let within = scope.under(&sig.notes(&block.attrs));
                            for item in &block.items {

                                match item {

                                    ForeignItem::Fn(f) => self.list(&within, &sig.notes(&f.attrs), Listed {vis: sig.vis(&f.vis), sig: sig.function(&f.sig, None), ..within.item("fn", &f.sig.ident)}),
                                    ForeignItem::Static(s) => {

                                        let text = sig.named(s.static_token.span.start(), &s.ident, s.ty.span().end(), None);
                                        self.list(&within, &sig.notes(&s.attrs), Listed {vis: sig.vis(&s.vis), sig: text, ..within.item("static", &s.ident)});

                                    }
                                    _ => {}

                                }

                            }

                        }
                        Item::Mod(m) => self.module(m, scope),
                        Item::Trait(t) => self.trait_(t, None, scope),
                        Item::Impl(i) => self.impl_(i, None, scope),
                        Item::Verbatim(tokens) => match Mended::of(tokens) {

                            Some(Mended {from, item: Item::Trait(t)}) => self.trait_(&t, Some(from), scope),
                            Some(Mended {from, item: Item::Impl(i)}) => self.impl_(&i, Some(from), scope),
                            _ => self.unread(tokens, scope, "", Owner::Module),

                        },
                        _ => {}

                    }

                }

                fn module(&mut self, module: &ItemMod, scope: &Scope<'t>) {

                    let notes = scope.sig.notes(&module.attrs);
                    self.list(scope, &notes, Listed {vis: scope.sig.vis(&module.vis), sig: format!("mod {}", module.ident), ..scope.item("mod", &module.ident)});
                    let inner = scope.enter(&module.ident.to_string(), &notes);
                    match &module.content {

                        Some((_, items)) => for item in items {self.item(item, &inner);},
                        None => {

                            let found = self.index(&format!("{}.rs", inner.dir)).or_else(|| self.index(&format!("{}/mod.rs", inner.dir)));
                            if let Some(at) = found {self.file(at, &inner.cfgs, inner.listed);}

                        }

                    }

                }

                fn trait_(&mut self, t: &ItemTrait, konst: Option<LineColumn>, scope: &Scope<'t>) {

                    let (sig, notes, of) = (&scope.sig, scope.sig.notes(&t.attrs), t.ident.to_string());
                    let vis = sig.vis(&t.vis);
                    let fns: Vec<String> = t.items.iter().filter_map(|item| match item {TraitItem::Fn(f) => Some(f.sig.ident.to_string()), _ => None}).collect();
                    let head = sig.text.cut(konst.unwrap_or(t.trait_token.span.start()), t.brace_token.span.open().start());
                    self.list(scope, &notes, Listed {vis: vis.clone(), sig: format!("{head} {{{}}}", fns.join(", ")), ..scope.item("trait", &t.ident)});
                    let within = scope.under(&notes);
                    for item in &t.items {

                        let (attrs, kind, name, text) = match item {

                            TraitItem::Fn(f) => {

                                // A bare declaration never runs, so no place can fall in it.
                                if f.default.is_some() {self.trace(scope, Some(&of), &f.sig);}
                                (&f.attrs, "fn", &f.sig.ident, sig.function(&f.sig, Some(&of)))

                            }
                            TraitItem::Const(c) => (&c.attrs, "const", &c.ident, sig.named(c.const_token.span.start(), &c.ident, c.ty.span().end(), Some(&of))),
                            TraitItem::Type(ty) => (&ty.attrs, "type", &ty.ident, sig.named(ty.type_token.span.start(), &ty.ident, ty.semi_token.span.start(), Some(&of))),
                            TraitItem::Verbatim(tokens) => {self.unread(tokens, &within, &of, Owner::Trait); continue;}
                            _ => continue,

                        };
                        self.list(&within, &sig.notes(attrs), Listed {of: of.clone(), owner: Owner::Trait, vis: vis.clone(), sig: text, ..within.item(kind, name)});

                    }

                }

                fn impl_(&mut self, i: &ItemImpl, konst: Option<LineColumn>, scope: &Scope<'t>) {

                    let (sig, notes, of) = (&scope.sig, scope.sig.notes(&i.attrs), Sig::owner(&i.self_ty));
                    if let Some((path, _)) = &i.trait_ {

                        let name = path.segments.last().map_or("Unknown".to_string(), |last| last.ident.to_string());
                        let head = sig.text.cut(konst.unwrap_or(i.impl_token.span.start()), i.brace_token.span.open().start());
                        // with its arguments as written: `From<Fail>` and `From<Msg>` for one type are two functions called `from`
                        let label = format!("({} for {of})", path.segments.last().map_or(name.clone(), |last| sig.text.cut(last.span().start(), last.span().end())));
                        self.list(scope, &notes, Listed {of, sig: head, ..scope.row("impl", name, i.impl_token.span.start().line)});
                        for item in &i.items {if let ImplItem::Fn(f) = item {self.trace(scope, Some(&label), &f.sig);}}
                        return;

                    }
                    let within = scope.under(&notes);
                    for item in &i.items {

                        let (attrs, kind, name, vis, text) = match item {

                            ImplItem::Fn(f) => {

                                self.trace(scope, Some(&of), &f.sig);
                                (&f.attrs, "fn", &f.sig.ident, &f.vis, sig.function(&f.sig, Some(&of)))

                            }
                            ImplItem::Const(c) => (&c.attrs, "const", &c.ident, &c.vis, sig.named(c.const_token.span.start(), &c.ident, c.ty.span().end(), Some(&of))),
                            ImplItem::Verbatim(tokens) => {self.unread(tokens, &within, &of, Owner::Type); continue;}
                            _ => continue,

                        };
                        self.list(&within, &sig.notes(attrs), Listed {of: of.clone(), owner: Owner::Type, vis: sig.vis(vis), sig: text, ..within.item(kind, name)});

                    }

                }

                fn unread(&mut self, tokens: &TokenStream, scope: &Scope<'t>, of: &str, owner: Owner) {

                    let span = tokens.span();
                    let text: String = scope.sig.text.cut(span.start(), span.end()).chars().take(90).collect();
                    let notes = Notes {hidden: false, exported: false, cfgs: Vec::new(), doc: String::new()};
                    self.list(scope, &notes, Listed {of: of.to_string(), owner, sig: text, ..scope.row("unread", String::new(), span.start().line)});

                }

                fn trace(&mut self, scope: &Scope<'t>, owner: Option<&str>, sig: &Signature) {

                    let mut parts = scope.mods.clone();
                    parts.extend(owner.map(str::to_string));
                    parts.push(sig.ident.to_string());
                    self.rows[scope.at].fns.push(Traced {line: sig.fn_token.span.start().line, name: parts.join("::")});

                }

                fn list(&mut self, scope: &Scope<'t>, notes: &Notes, mut row: Listed) {

                    if !scope.listed || notes.hidden {return;}
                    row.doc = notes.doc.clone();
                    row.cfgs.extend(notes.cfgs.iter().cloned());
                    self.rows[scope.at].items.push(row);

                }

            }

        }

        mod scope {

            use super::*;

            impl<'t> Scope<'t> {

                /// `src/a/b.rs` is module `a::b` and its `mod x;` children live in `src/a/b`; `lib.rs`, `main.rs` and `mod.rs` name their directory.
                pub fn of(at: usize, text: &'t Text, cfgs: &[String], listed: bool) -> Scope<'t> {

                    let whole = text.file.strip_suffix(".rs").unwrap_or(&text.file);
                    let inner = text.file.starts_with("src/");

                    // a file given by itself, not as part of a crate's `src/`, is a module of its own name
                    let mut mods: Vec<String> = if inner {whole["src/".len()..].split('/').map(str::to_string).collect()} else {vec![whole.rsplit('/').next().unwrap_or(whole).to_string()]};
                    let named = mods.len() == 1 && matches!(mods[0].as_str(), "lib" | "main");
                    let stands = named || mods.last().is_some_and(|last| last == "mod");
                    if stands {mods.pop();}
                    let dir = match (inner, stands) {

                        (true, _) => std::iter::once("src").chain(mods.iter().map(String::as_str)).collect::<Vec<&str>>().join("/"),
                        (false, true) => whole.rsplit_once('/').map_or(String::new(), |(dir, _)| dir.to_string()),
                        (false, false) => whole.to_string(),

                    };
                    return Scope {at, sig: Sig {text}, mods, dir, cfgs: cfgs.to_vec(), listed};

                }

                /// The same place seen from inside something carrying these attributes (a trait, an impl, a file's inner attributes).
                pub fn under(&self, notes: &Notes) -> Scope<'t> {

                    let mut inner = self.clone();
                    inner.cfgs.extend(notes.cfgs.iter().cloned());
                    inner.listed &= !notes.hidden;
                    return inner;

                }

                pub fn enter(&self, module: &str, notes: &Notes) -> Scope<'t> {

                    let mut inner = self.under(notes);
                    inner.mods.push(module.to_string());
                    inner.dir = format!("{}/{module}", self.dir);
                    return inner;

                }

                pub fn row(&self, kind: &'static str, name: String, line: usize) -> Listed {

                    return Listed {

                        mods: self.mods.join("::"), kind, name, of: String::new(), sig: String::new(), doc: String::new(),
                        vis: String::new(), public: false, line, cfgs: self.cfgs.clone(), owner: Owner::Module,

                    };

                }

                pub fn item(&self, kind: &'static str, name: &Ident) -> Listed {return self.row(kind, name.to_string(), name.span().start().line);}

            }

        }

        mod notes {

            use super::{Notes, Sig};
            use syn::spanned::Spanned;
            use syn::{Attribute, Expr, ExprLit, Lit, Meta};

            impl Notes {

                pub(in super::super) fn read(sig: &Sig, attrs: &[Attribute]) -> Notes {

                    let mut notes = Notes {hidden: false, exported: false, cfgs: Vec::new(), doc: String::new()};
                    let mut lines = Vec::new();
                    for attr in attrs {

                        match &attr.meta {

                            Meta::NameValue(pair) if pair.path.is_ident("doc") => if let Expr::Lit(ExprLit {lit: Lit::Str(line), ..}) = &pair.value {

                                let line = line.value();
                                if !line.trim().is_empty() {lines.push(line.trim().to_string());}

                            },
                            Meta::List(list) if list.path.is_ident("cfg") => {

                                notes.hidden |= list.tokens.to_string() == "test";
                                notes.cfgs.push(sig.text.cut(attr.meta.span().start(), attr.meta.span().end()));

                            }
                            Meta::List(list) if list.path.is_ident("doc") => notes.hidden |= list.tokens.to_string() == "hidden",
                            meta if meta.path().is_ident("macro_export") => notes.exported = true,
                            _ => {}

                        }

                    }
                    notes.doc = Notes::sentence(&lines.join(" "));
                    return notes;

                }

                /// Up to the first `. ` that is not the end of an ellipsis, and never past 220 chars.
                fn sentence(doc: &str) -> String {

                    let chars: Vec<char> = doc.chars().collect();
                    let stop = (0..chars.len()).find(|&at| chars[at] == '.' && chars.get(at + 1) == Some(&' ') && (at == 0 || chars[at - 1] != '.'));
                    let end = stop.map_or(chars.len(), |at| at + 1).min(220);
                    return chars[..end].iter().collect();

                }

            }

        }

        mod sig {

            use super::Sig;
            use proc_macro2::{Ident, LineColumn, TokenTree};
            use syn::spanned::Spanned;
            use syn::{Attribute, Field, Fields, FieldsNamed, Generics, ItemUse, Macro, Signature, Type, UseTree, Visibility};

            impl<'t> Sig<'t> {

                pub fn notes(&self, attrs: &[Attribute]) -> super::Notes {return super::Notes::read(self, attrs);}

                /// The text from `from` to `to`, with `Of::` put before the name when the item belongs to a type or trait.
                pub fn named(&self, from: LineColumn, name: &Ident, to: LineColumn, of: Option<&str>) -> String {

                    let Some(of) = of else {return self.text.cut(from, to);};
                    let (head, tail) = (self.text.cut(from, name.span().start()), self.text.cut(name.span().start(), to));
                    return if head.is_empty() {format!("{of}::{tail}")} else {format!("{head} {of}::{tail}")};

                }

                pub fn function(&self, sig: &Signature, of: Option<&str>) -> String {

                    let span = sig.span();
                    return self.named(span.start(), &sig.ident, span.end(), of);

                }

                /// Keyword, name and generics of a struct, union or enum.
                pub fn head(&self, from: LineColumn, name: &Ident, generics: &Generics) -> String {

                    let end = generics.gt_token.as_ref().map_or(name.span().end(), |gt| gt.span.end());
                    return self.text.cut(from, end);

                }

                pub fn fields(&self, fields: &Fields) -> String {

                    return match fields {

                        Fields::Unit => String::new(),
                        Fields::Named(named) => self.record(named),
                        Fields::Unnamed(tuple) => {

                            let open = tuple.unnamed.iter().filter(|field| matches!(field.vis, Visibility::Public(_)));
                            let mut shown: Vec<String> = open.map(|field| self.text.cut(field.ty.span().start(), field.ty.span().end())).collect();
                            if shown.len() < tuple.unnamed.len() {shown.push("..".to_string());}
                            format!("({})", shown.join(", "))

                        }

                    };

                }

                pub fn record(&self, named: &FieldsNamed) -> String {

                    let open: Vec<&Field> = named.named.iter().filter(|field| matches!(field.vis, Visibility::Public(_))).collect();
                    let listed = |typed: bool| -> String {

                        let mut shown: Vec<String> = open.iter().filter_map(|field| {

                            let name = field.ident.as_ref()?;
                            return Some(if typed {self.text.cut(name.span().start(), field.ty.span().end())} else {name.to_string()});

                        }).collect();
                        if open.len() < named.named.len() {shown.push("..".to_string());}
                        return shown.join(", ");

                    };
                    let typed = listed(true);
                    return format!(" {{{}}}", if typed.chars().count() > 150 {listed(false)} else {typed});

                }

                /// `use path::{a,b}`: a space survives only between two words (`a as b`).
                pub fn import(&self, item: &ItemUse) -> String {

                    let from = item.leading_colon.as_ref().map_or(item.tree.span().start(), |colons| colons.spans[0].start());
                    let loose: Vec<char> = self.text.cut(from, item.semi_token.span.start()).chars().collect();
                    let word = |at: Option<&char>| at.is_some_and(|c| c.is_alphanumeric() || *c == '_');
                    let tight: String = (0..loose.len()).filter(|&at| loose[at] != ' ' || (word(loose.get(at.wrapping_sub(1))) && word(loose.get(at + 1)))).map(|at| loose[at]).collect();
                    return format!("use {tight}");

                }

                /// The last named segment of a `use`; a glob or a group is named by the path before it.
                pub fn imported(tree: &UseTree, before: &str) -> String {

                    return match tree {

                        UseTree::Path(path) => Self::imported(&path.tree, &path.ident.to_string()),
                        UseTree::Name(name) => name.ident.to_string(),
                        UseTree::Rename(rename) => rename.rename.to_string(),
                        _ => before.to_string(),

                    };

                }

                /// Each arm's matcher: the groups of a `macro_rules!` body alternate matcher, body.
                pub fn arms(&self, rules: &Macro) -> String {

                    let groups = rules.tokens.clone().into_iter().filter_map(|tree| match tree {TokenTree::Group(group) => Some(group), _ => None});
                    let arms: Vec<String> = groups.step_by(2).map(|group| self.text.cut(group.span().start(), group.span().end()).chars().take(90).collect()).collect();
                    return arms.join(" | ");

                }

                pub fn vis(&self, vis: &Visibility) -> String {

                    return match vis {

                        Visibility::Public(_) => "pub".to_string(),
                        Visibility::Restricted(to) => self.text.cut(to.pub_token.span.start(), to.paren_token.span.close().end()),
                        Visibility::Inherited => String::new(),

                    };

                }

                /// The last path segment of an impl's self type, looking through references.
                pub fn owner(ty: &Type) -> String {

                    return match ty {

                        Type::Reference(reference) => Self::owner(&reference.elem),
                        Type::Paren(paren) => Self::owner(&paren.elem),
                        Type::Group(group) => Self::owner(&group.elem),
                        Type::Path(path) => path.path.segments.last().map_or("Unknown".to_string(), |last| last.ident.to_string()),
                        _ => "Unknown".to_string(),

                    };

                }

            }

        }

    }

    /// Decides `public` for every API row, from the rows alone.
    mod reach {

        use super::*;

        /// Modules by full path with whether each is plain `pub`, and the `pub use` texts standing in each module.
        struct Doors {open: HashMap<String,bool>, uses: HashMap<String,Vec<String>>}
        /// Type and trait names the crate declares, with whether each can be named from outside.
        struct Types {known: HashMap<String,bool>}

        /// With a root, what it does not reach is offered by nobody and plays no part in what is; with none, a `pub` is taken at its word.
        pub(super) fn mark(files: &mut [Rows], rooted: bool) {

            let mut outside: Vec<Vec<Listed>> = files.iter_mut().map(|rows| if rooted && !rows.inside {std::mem::take(&mut rows.items)} else {Vec::new()}).collect();
            let doors = Doors::read(files);
            for row in files.iter_mut().flat_map(|rows| rows.items.iter_mut()).filter(|row| row.owner == Owner::Module) {row.public = doors.exported(row);}
            let types = Types::read(files);
            for row in files.iter_mut().flat_map(|rows| rows.items.iter_mut()) {

                match (row.owner, row.kind) {

                    (Owner::Type, _) => row.public = row.vis == "pub" && types.reachable(&row.of),
                    (Owner::Trait, _) => row.public = types.reachable(&row.of),
                    (Owner::Module, "impl") => row.public = types.reachable(&row.of) && types.reachable(&row.name),
                    _ => {}

                }

            }

            for (rows, mut kept) in files.iter_mut().zip(outside.drain(..)) {

                if !rooted {for row in &mut rows.items {row.public = row.vis == "pub";}}
                for row in &mut kept {row.public = false;}
                if !kept.is_empty() {rows.items = kept;}

            }

        }

        mod doors {

            use super::*;

            impl Doors {

                pub(in super::super) fn read(files: &[Rows]) -> Doors {

                    let mut doors = Doors {open: HashMap::new(), uses: HashMap::new()};
                    for row in files.iter().flat_map(|rows| rows.items.iter()) {

                        match row.kind {

                            "mod" => {doors.open.insert(Doors::join(&row.mods, &row.name), row.vis == "pub");}
                            "use" if row.vis == "pub" => {

                                let path = row.sig.strip_prefix("use ").unwrap_or(&row.sig);
                                doors.uses.entry(row.mods.clone()).or_default().push(path.strip_prefix("self::").unwrap_or(path).to_string());

                            }
                            _ => {}

                        }

                    }
                    return doors;

                }

                /// Plain `pub`, and every private module on the way out is opened in its parent.
                pub(in super::super) fn exported(&self, row: &Listed) -> bool {

                    // #[macro_export] puts a macro at the crate root whatever module it is written in.
                    if row.kind == "macro" {return row.vis == "pub";}
                    if row.vis != "pub" || row.kind == "unread" {return false;}
                    let path: Vec<&str> = row.mods.split("::").filter(|part| !part.is_empty()).collect();
                    return (0..path.len()).all(|depth| {

                        if self.open.get(&path[..=depth].join("::")) == Some(&true) {return true;}
                        let next = path.get(depth + 1).copied().unwrap_or(&row.name);
                        return self.opened(&path[..depth].join("::"), path[depth], &[&row.name, next]);

                    });

                }

                fn opened(&self, parent: &str, module: &str, wanted: &[&str]) -> bool {

                    let Some(uses) = self.uses.get(parent) else {return false;};
                    return uses.iter().any(|path| {

                        let Some(rest) = path.strip_prefix(module).and_then(|rest| rest.strip_prefix("::")) else {return false;};
                        let group = rest.strip_prefix('{').and_then(|inner| inner.strip_suffix('}'));
                        let names = |one: &str| wanted.iter().any(|want| one == *want || one.strip_prefix(want).is_some_and(|more| more.starts_with(" as ")));
                        return rest == "*" || names(rest) || group.is_some_and(|inner| inner.split(',').any(names));

                    });

                }

                fn join(mods: &str, name: &str) -> String {return if mods.is_empty() {name.to_string()} else {format!("{mods}::{name}")};}

            }

        }

        mod types {

            use super::*;

            impl Types {

                pub(in super::super) fn read(files: &[Rows]) -> Types {

                    let mut known: HashMap<String,bool> = HashMap::new();
                    let declared = || files.iter().flat_map(|rows| rows.items.iter()).filter(|row| row.owner == Owner::Module);
                    for row in declared().filter(|row| matches!(row.kind, "struct" | "enum" | "union" | "type" | "trait")) {*known.entry(row.name.clone()).or_default() |= row.public;}
                    for alias in declared().filter(|row| row.kind == "type" && row.public) {

                        let Some((_, target)) = alias.sig.split_once('=') else {continue;};
                        for word in target.split(|c: char| !c.is_alphanumeric() && c != '_') {if let Some(reached) = known.get_mut(word) {*reached = true;}}

                    }
                    return Types {known};

                }

                /// A name the crate does not declare (another crate's, a generic, a macro's product) is taken as reachable.
                pub(in super::super) fn reachable(&self, name: &str) -> bool {return self.known.get(name).copied().unwrap_or(true);}

            }

        }

    }

}

mod item {

    use super::Item;
    use std::fmt;

    impl Item<'_> {

        /// Whether the printed line contains every filter, whatever the case.
        pub fn has(&self, filters: &[impl AsRef<str>]) -> bool {

            let line = self.to_string().to_lowercase();

            return filters.iter().all(|filter| line.contains(&filter.as_ref().to_lowercase()));

        }

        /// The item as one JSON object, its fields in the order they are declared.
        pub fn json(&self) -> String {

            let mut out = format!(

                "{{\"package\":{},\"mods\":{},\"kind\":{},\"name\":{},\"of\":{},\"sig\":{},\"doc\":{},\"vis\":{},\"public\":{},\"file\":{},\"line\":{}",
                quoted(self.package), quoted(self.mods), quoted(self.kind), quoted(self.name), quoted(self.of), quoted(self.sig), quoted(self.doc), quoted(self.vis), self.public, quoted(self.file), self.line,

            );

            if !self.cfgs.is_empty() {out += &format!(",\"cfgs\":[{}]", self.cfgs.iter().map(|cfg| quoted(cfg)).collect::<Vec<_>>().join(","));}

            return out + "}";

        }

    }

    /// What is not offered says why: its own visibility, or a `pub` that nothing brings out of the crate.
    impl fmt::Display for Item<'_> {

        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {

            f.write_str(self.package)?;

            if !self.mods.is_empty() {write!(f, "::{}", self.mods)?;}

            match (self.public, self.vis) {

                (true, _) => write!(f, "  {}", self.sig)?,
                (false, "") => write!(f, "  (private) {}", self.sig)?,
                (false, "pub") => write!(f, "  {}  (not exported)", self.sig)?,
                (false, vis) => write!(f, "  {vis} {}", self.sig)?,

            }

            if !self.doc.is_empty() {write!(f, "  // {}", self.doc)?;}

            write!(f, "  [{}:{}]", self.file, self.line)?;

            for cfg in self.cfgs {write!(f, "  #[{cfg}]")?;}

            return Ok(());

        }

    }

    fn quoted(text: &str) -> String {

        let mut out = String::from("\"");

        for c in text.chars() {

            match c {'"' => out += "\\\"", '\\' => out += "\\\\", '\n' => out += "\\n", '\t' => out += "\\t", c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32), c => out.push(c)}

        }

        return out + "\"";

    }

}

mod ask {

    use super::{Ask, Item};
    use std::io::Write;

    impl<'a> Ask<'a> {

        /// The flags wherever they stand; every other word is a filter, in the order given.
        pub fn read(words: &'a [String]) -> Ask<'a> {

            let mut ask = Ask {filters: Vec::new(), all: false, json: false};

            for word in words {match word.as_str() {"--all" => ask.all = true, "--json" => ask.json = true, word => ask.filters.push(word)}}

            return ask;

        }

        pub fn keeps(&self, item: &Item) -> bool {return (self.all || item.public) && item.has(&self.filters);}

        /// Prints those of `items` it keeps, a line each or a JSON object each, and says how many.
        pub fn print<'i>(&self, items: impl IntoIterator<Item = Item<'i>>) -> std::io::Result<usize> {

            let (mut out, mut kept) = (std::io::stdout().lock(), 0);

            for item in items.into_iter().filter(|item| self.keeps(item)) {

                let line = if self.json {item.json()} else {item.to_string()};

                kept += 1;

                // write_all and not println!: a closed pipe (`| head`) is a reason to stop, where println! panics.
                match out.write_all(format!("{line}\n").as_bytes()) {

                    Ok(()) => {},
                    Err(gone) if gone.kind() == std::io::ErrorKind::BrokenPipe => break,
                    Err(other) => return Err(other),

                }

            }

            return Ok(kept);

        }

    }

}

#[cfg(test)]
mod tests {

    use super::*;
    use scan::*;
    use std::path::Path;

    /// `handrolled` itself, the crate this one stands beside: read as `hr` would read it.
    fn beside() -> Table {return Table::read("handrolled".to_string(), Target::Crate(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))), true, true).unwrap();}

    fn one<'t>(table: &'t Table, kind: &str, of: &str, name: &str) -> Item<'t> {

        let found: Vec<Item> = table.files.iter().flat_map(|rows| rows.items.iter().map(|row| row.item(&table.package, &rows.file))).filter(|item| item.kind == kind && item.of == of && item.name == name).collect();

        assert_eq!(found.len(), 1, "{kind} {of} {name}: {found:?}");

        return found[0];

    }

    #[test]
    fn a_crate_is_read_as_it_is_written_and_where() {

        let table = beside();
        let name = one(&table, "fn", "", "name");

        assert_eq!((name.package, name.mods, name.file, name.sig), ("handrolled", "fallible::src", "src/fallible.rs", "fn name(place: Place) -> Option<&'static str>"));
        assert_eq!(std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../src/fallible.rs")).unwrap().lines().nth(name.line - 1).unwrap().trim(), "pub fn name(place: Place) -> Option<&'static str> {");
        assert!(name.doc == "The function a place falls in." && table.unread.is_empty());
        assert_eq!(one(&table, "struct", "", "Moment").sig, "struct Moment {..}");
        assert_eq!(one(&table, "trait", "", "Work").sig, "trait Work: Send + Sync + 'static {again, wait, life, end, ended}");
        assert_eq!(one(&table, "fn", "Work", "end").sig, "fn Work::end(&self)");
        assert_eq!(one(&table, "macro", "", "SrcCrate").sig, "macro SrcCrate! ()");
        assert_eq!(one(&table, "trait", "", "AsMath").sig, "const trait AsMath: Sized {pieces, as_math}");
        assert_eq!(one(&table, "fn", "PathLock", "acquire").sig, "fn PathLock::acquire(path: impl AsRef<std::path::Path>, wait: Duration) -> Attempt<Self>");

    }

    #[test]
    fn what_a_crate_offers_is_told_from_what_it_keeps() {

        let table = beside();
        let items: Vec<Item> = table.files.iter().flat_map(|rows| rows.items.iter().map(|row| row.item(&table.package, &rows.file))).collect();

        // `Fail` is `pub` in the private `fallible`, brought out by the root's `pub use fallible::*`, and `Exact` is a `pub type` with impls of its own.
        assert!(one(&table, "struct", "", "Fail").public && one(&table, "fn", "Fail", "kind").public && one(&table, "fn", "Exact", "as_metric").public);

        // `Inner` is `pub` in a private module nothing brings it out of, `Engine::late` is `pub(super)`, `Runner` is private, and `src` is a private module.
        let (own, late, name) = (one(&table, "fn", "Inner", "own"), one(&table, "fn", "Engine", "late"), one(&table, "fn", "", "name"));
        let runner = items.iter().find(|item| item.sig == "impl Work for Runner").unwrap();

        assert_eq!((own.vis, own.public, late.vis, late.public, name.vis, name.public, runner.public), ("pub", false, "pub(super)", false, "pub", false, false));
        assert!(own.to_string().contains("fn Inner::own(&self) -> bool  (not exported)  // "), "{own}");
        assert!(late.to_string().contains("  pub(super) fn Engine::late(") && runner.to_string().contains("  (private) impl Work for Runner  ["));

        // what is `#[doc(hidden)]` or built only for tests is not there at all, and a `#[cfg]` stays on what stands under it
        assert!(items.iter().all(|item| item.name != "register" && !item.mods.split("::").any(|part| part == "tests")));

        let local: Vec<&[String]> = items.iter().filter(|item| item.of == "Offset" && item.name == "local_at").map(|item| item.cfgs).collect();

        assert_eq!(local, [&["cfg(unix)".to_string()][..], &["cfg(not(unix))".to_string()][..]]);

    }

    #[test]
    fn the_functions_of_a_file_are_named_for_a_trace() {

        let table = beside();
        let named = |file: &str, name: &str| table.files.iter().find(|rows| rows.file == file).unwrap().fns.iter().any(|traced| traced.name == name);

        assert!(named("src/fallible.rs", "fallible::src::name") && named("src/fallible.rs", "fallible::tests::into_result") && named("src/lib.rs", "walk::tests::(Set for Big)::same"));

    }

    #[test]
    fn files_by_themselves_are_modules_of_their_own_names_and_a_broken_one_is_named() {

        let dir = std::env::temp_dir().join(format!("handrolled_api_{}", std::process::id()));

        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("tools.rs"), "/// Adds.\npub fn add(a: u8, b: u8) -> u8 {return a + b;}\nfn hidden() {}\n").unwrap();
        std::fs::write(dir.join("half.rs"), "pub fn broken( {\n").unwrap();

        let table = Table::read("loose".to_string(), Target::Files(&[dir.join("tools.rs"), dir.join("half.rs")]), true, true).unwrap();
        let (add, hidden) = (one(&table, "fn", "", "add"), one(&table, "fn", "", "hidden"));

        assert_eq!((add.mods, add.public, add.doc, hidden.public), ("tools", true, "Adds.", false));
        assert!(table.unread.len() == 1 && table.unread[0].contains("half.rs:1"), "{:?}", table.unread);

        let _ = std::fs::remove_dir_all(&dir);

    }


    fn item<'a>(vis: &'a str, public: bool, cfgs: &'a [String]) -> Item<'a> {

        return Item {package: "made", mods: "a::b", kind: "fn", name: "go", of: "", sig: "fn go(text: &str)", doc: "Goes \"there\".", vis, public, file: "src/a/b.rs", line: 7, cfgs};

    }

    #[test]
    fn a_line_says_what_is_not_offered_and_why() {

        let gated = ["cfg(unix)".to_string(), "cfg(feature = \"x\")".to_string()];

        assert_eq!(item("pub", true, &[]).to_string(), "made::a::b  fn go(text: &str)  // Goes \"there\".  [src/a/b.rs:7]");
        assert_eq!(item("", false, &[]).to_string(), "made::a::b  (private) fn go(text: &str)  // Goes \"there\".  [src/a/b.rs:7]");
        assert_eq!(item("pub(crate)", false, &[]).to_string(), "made::a::b  pub(crate) fn go(text: &str)  // Goes \"there\".  [src/a/b.rs:7]");
        assert_eq!(item("pub", false, &gated).to_string(), "made::a::b  fn go(text: &str)  (not exported)  // Goes \"there\".  [src/a/b.rs:7]  #[cfg(unix)]  #[cfg(feature = \"x\")]");
        assert_eq!(Item {mods: "", doc: "", ..item("pub", true, &[])}.to_string(), "made  fn go(text: &str)  [src/a/b.rs:7]");

    }

    #[test]
    fn json_is_one_object_with_its_text_escaped() {

        let gated = ["cfg(feature = \"x\")".to_string()];

        assert_eq!(item("pub", true, &[]).json(), r#"{"package":"made","mods":"a::b","kind":"fn","name":"go","of":"","sig":"fn go(text: &str)","doc":"Goes \"there\".","vis":"pub","public":true,"file":"src/a/b.rs","line":7}"#);
        assert!(item("pub", true, &gated).json().ends_with(r#""line":7,"cfgs":["cfg(feature = \"x\")"]}"#));
        assert!(Item {doc: "a\tb\\c\u{1}", ..item("pub", true, &[])}.json().contains(r#""doc":"a\tb\\c\u0001""#));

    }

    #[test]
    fn an_ask_keeps_by_every_filter_and_by_what_is_offered() {

        let words = ["GO(".to_string(), "--all".to_string(), "src/a".to_string(), "--json".to_string()];
        let ask = Ask::read(&words);

        assert_eq!((ask.filters.clone(), ask.all, ask.json), (vec!["GO(", "src/a"], true, true));
        assert!(ask.keeps(&item("pub", true, &[])) && ask.keeps(&item("", false, &[])));

        let ask = Ask::read(&words[..1]);

        assert!(ask.keeps(&item("pub", true, &[])) && !ask.keeps(&item("", false, &[])) && !Ask::read(&["nowhere".to_string()]).keeps(&item("pub", true, &[])));

    }

}
