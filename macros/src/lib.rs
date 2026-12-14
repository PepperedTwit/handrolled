//! The proc-macro half of `handrolled`: depend on `handrolled`, which re-exports
//! these macros, not on this crate directly. Generated code names `Fail` bare, so it must be in scope at
//! the call, since proc macros have no `$crate`.

extern crate proc_macro;
use proc_macro2::TokenStream as TokenStream2;
use syn::spanned::Spanned;
use proc_macro::TokenStream;
use quote::{quote, ToTokens};
use std::collections::HashSet;

use traits::*;
use str_path::*;
use syn_folder::*;

type Attempt<T> = Result<T, String>;

/// `Fail!("message")` or `Fail!("format {}", args...)`: a `Fail` located at the caller.
///
/// A message with nothing to fill in (a lone literal, `concat!(...)` or `stringify!(...)`) stays a `&'static str`,
/// so the `Fail` can be built in a `const`; with a placeholder or arguments it goes through `format!`.
/// In a lone literal `{{` and `}}` become `{` and `}`, as `format!` would print them; in `concat!(...)` or `stringify!(...)` alone, braces are not format syntax.
/// Expands to `Fail::new(...)`, so `Fail` must be in scope at the call (`use handrolled::*`).
/// A kind for a caller to tell the failure by goes ahead of the message: `Fail!("busy": "gave way to {job}")`, or a constant in place of the literal.
#[proc_macro] #[allow(non_snake_case)]
pub fn Fail(input: TokenStream) -> TokenStream {

    struct Input {literal: syn::LitStr, args: TokenStream2}

    impl syn::parse::Parse for Input {

        fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {

            // Everything after the literal goes to `format!` untouched: the comma, positional and named arguments.
            return Ok(Self {literal: input.parse()?, args: input.parse()?});

        }

    }

    // A string-making macro in place of the literal: there is no text to inspect yet, so the compiler does the rest.
    let input = TokenStream2::from(input);

    // A kind ahead of the message, as `kind: message`: the first lone colon before any comma (the second colon of a `::` is not one).
    let (kind, input) = {

        use proc_macro2::{Spacing, TokenTree};

        let tokens: Vec<TokenTree> = input.clone().into_iter().collect();
        let colon = |token: &TokenTree, spacing: Spacing| matches!(token, TokenTree::Punct(p) if p.as_char() == ':' && p.spacing() == spacing);

        let ahead = tokens.iter().take_while(|token| !matches!(token, TokenTree::Punct(p) if p.as_char() == ',')).count();
        let at = (0..ahead).find(|&at| colon(&tokens[at], Spacing::Alone) && !(at > 0 && colon(&tokens[at - 1], Spacing::Joint)));

        match at {

            Some(at) => {let kind: TokenStream2 = tokens[..at].iter().cloned().collect(); (quote!(::core::option::Option::Some(#kind)), tokens[at + 1..].iter().cloned().collect())},

            None => (quote!(::core::option::Option::None), input),

        }

    };

    if let Ok(syn::Expr::Macro(message)) = syn::parse2::<syn::Expr>(input.clone().into_iter().take_while(|token| !matches!(token, proc_macro2::TokenTree::Punct(p) if p.as_char() == ',')).collect()) {

        let args: TokenStream2 = input.into_iter().skip_while(|token| !matches!(token, proc_macro2::TokenTree::Punct(p) if p.as_char() == ',')).collect();

        // More than a lone trailing comma means arguments, so it is a format string.
        let message = if args.clone().into_iter().nth(1).is_some() {quote!(::std::format!(#message #args))} else {quote!(#message)};

        return quote!(Fail::new(#message, ::std::panic::Location::caller(), #kind)).into();

    }

    let Input {literal, args} = match syn::parse2::<Input>(input) {Ok(input) => input, Err(error) => return error.to_compile_error().into()};

    // The literal as plain text, if `format!` would have nothing to do: no arguments, and no brace that isn't doubled.
    let plain = 'plain: {

        // A lone trailing comma is still "no arguments".
        let mut tokens = args.clone().into_iter();

        if tokens.next().is_some() && tokens.next().is_some() {break 'plain None;}

        let text = literal.value();

        let mut plain = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();

        while let Some(c) = chars.next() {

            // A doubled brace is an escaped one. A single brace is a placeholder (or a mistake), so `format!` takes over.
            if matches!(c, '{' | '}') && chars.next_if_eq(&c).is_none() {break 'plain None;}

            plain.push(c);

        }

        // The caller's span, so an error about the message points at their literal.
        Some(syn::LitStr::new(&plain, literal.span()))

    };

    let message = match plain {

        Some(plain) => quote!(#plain),

        None => quote!(::std::format!(#literal #args)),

    };

    return quote!(Fail::new(#message, ::std::panic::Location::caller(), #kind)).into();

}

/// `&[(file, &[(line, "mod::Type::fn")])]` for every function in the calling crate's `src/`,
/// sorted by line, so a `Location` can be resolved to the function it falls in.
#[proc_macro] #[allow(non_snake_case)]
pub fn Src(_: TokenStream) -> TokenStream {

    // Parse with proc-macro2's own implementation: under the compiler's, spans of parsed strings
    // carry no line numbers. Undone on every path by the guard.
    struct Fallback;
    impl Drop for Fallback {fn drop(&mut self) {proc_macro2::fallback::unforce();}}

    proc_macro2::fallback::force();
    let _fallback = Fallback;

    return match src_table() {

        Ok(tokens) => tokens.into(),
        Err(msg) => quote!(compile_error!(#msg)).into(),

    };

}

fn src_table() -> Attempt<TokenStream2> {

    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").map_err(|e| format!("CARGO_MANIFEST_DIR: {e}"))?);

    // rustc names a file (`Location::file`) relative to its working directory, the root of the
    // workspace being built, when the file is under it, and absolute otherwise. Key the table the
    // same way.
    let cwd = std::env::current_dir().map_err(|e| format!("current_dir: {e}"))?;
    let prefix = manifest.strip_prefix(&cwd).map(|p| p.to_path_buf()).unwrap_or(manifest.clone());

    // Only src/: target/ and .git are not this crate's source.
    let folder = SynFolder::new(manifest.join("src"))?.update()?;

    let mut files = Vec::new();

    for (path, _, file) in folder.iter() {

        let rel = path.path().strip_prefix(&manifest).map_err(|e| format!("{path}: {e}"))?;
        let key = prefix.join(rel).to_string_lossy().replace('\\', "/");

        // `src/a/b.rs` holds module `a::b`; lib.rs, main.rs and mod.rs add no segment of their own.
        let mut module: Vec<String> = rel.iter().skip(1).map(|s| s.to_string_lossy().trim_end_matches(".rs").to_string()).collect();
        if matches!(module.last().map(String::as_str), Some("lib" | "main" | "mod")) {module.pop();}

        let mut fns: Vec<(usize, String)> = file.collect_fns()?
            .iter()
            .map(|f| (f.line(), module.iter().map(String::as_str).chain([f.to_string().as_str()]).filter(|s| !s.is_empty()).join("::")))
            .collect();

        fns.sort();

        let fns = fns.iter().map(|(line, name)| quote!((#line, #name)));

        files.push(quote!((#key, &[#(#fns),*])));

    }

    return Ok(quote!(&[#(#files),*]));

}

fn get_files(path: impl Into<StrPath>) -> Attempt<HashSet<StrPath>> {

    let path = path.into();

    if !path.is_dir() {return Err(format!("Path {} is not a directory", path));}

    return get_files(HashSet::new(), path);

    fn get_files(mut set: HashSet<StrPath>, path: impl Into<StrPath>) -> Attempt<HashSet<StrPath>> {

        let path: StrPath = path.into();

        if let Some(Ok(read)) = path.is_dir().then(|| path.read_dir()) {

            for entry in read {

                set = get_files(set, 
                
                    entry.map_err(|e| format!("Failed to read dir entry in {}: {}", path, e))?
                
                )?;

            }

        } else if path.is_file() {
            
            set.insert(path);

        }

        return Ok(set);

    }

}

mod traits {

    pub use fn_path::*;
    use super::*;

    pub trait Showable: ToTokens {

        fn to_str(&self) -> String {
            
            return self.to_token_stream().to_string();
        
        }

    }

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

    pub trait ExtPath: Showable {fn empty() -> syn::Path;}

    pub trait ExtItem {

        fn get(&self) -> &syn::Item;
        
        fn collect_fns(&self, vec: &mut Vec<FnPath>, mut path: syn::Path) -> syn::Result<()> {

            match self.get() {

                syn::Item::Fn(fn_) => {vec.push(FnPath::Fn(fn_.clone(), path.clone()));}

                syn::Item::Impl(item_impl) => {

                    let mut path = path.clone();

                    path.segments.push(syn::PathSegment {

                        ident: item_impl.self_ty.as_ref()
                            .ident()
                            .cloned()
                            .unwrap_or(syn::Ident::new("Unknown", item_impl.span())),

                        arguments: syn::PathArguments::None,

                    });

                    for item in item_impl.clone().items {

                        if let syn::ImplItem::Fn(method) = item {

                            vec.push(FnPath::Method(item_impl.clone(), method, path.clone()));

                        }
                    }
                }

                // Only default bodies: a bare declaration never runs, so nothing can fail in it.
                syn::Item::Trait(item_trait) => {

                    let mut path = path.clone();

                    path.segments.push(syn::PathSegment {
                        ident: item_trait.ident.clone(),
                        arguments: syn::PathArguments::None,
                    });

                    for item in &item_trait.items {

                        if let syn::TraitItem::Fn(method) = item && method.default.is_some() {

                            vec.push(FnPath::TraitFn(method.clone(), path.clone()));

                        }

                    }

                }

                syn::Item::Mod(item_mod) => {

                    if let Some((_, content)) = &item_mod.content {

                        path.segments.push(syn::PathSegment {
                            ident: item_mod.ident.clone(),
                            arguments: syn::PathArguments::None,
                        });

                        for item in content {item.collect_fns(vec, path.clone())?;}

                    }

                }

                _ => {}

            }

            return Ok(());

        }

    }
    
    pub trait ExtItemImpl {

        #[allow(unused)]
        fn get(&self) -> &syn::ItemImpl;

    }
    
    pub trait ExtType: Showable {

        fn _type(&self) -> &syn::Type;

        fn ident(&self) -> Option<&syn::Ident> {

            return match self._type() {

                syn::Type::Path(type_path) => {

                    Some(&type_path.path.segments
                        .last()
                        .expect("Type path has no segments")
                        .ident)

                },

                syn::Type::Reference(type_ref) => {

                    type_ref.elem.as_ref().ident()

                },

                _ => None,

            };

        }

    }

    pub trait ExtFile {

        fn get(&self) -> &syn::File;

        fn collect_fns<'a>(&'a self) -> Attempt<Vec<FnPath>> {

            let mut vec = Vec::new();

            for item in &self.get().items {

                item.collect_fns(&mut vec, syn::Path::empty())
                    .map_err(|err| format!("Failed to collect functions: {}", err))?;

            }

            return Ok(vec);

        }

    }

    pub trait Convert<T,E> {

        fn convert_include(self, f: impl FnOnce() -> String) -> Attempt<T>;

    }

    mod fn_path {

        use super::*;

        pub enum FnPath {

            Fn(syn::ItemFn, syn::Path),
            Method(syn::ItemImpl, syn::ImplItemFn, syn::Path),
            TraitFn(syn::TraitItemFn, syn::Path),

        }

        impl FnPath {

            pub fn sig(&self) -> &syn::Signature {

                match self {

                    FnPath::Fn(_fn, _) => &_fn.sig,
                    FnPath::Method(_, method, _) => &method.sig,
                    FnPath::TraitFn(method, _) => &method.sig,

                }

            }

            /// Line of the `fn` keyword. Needs the file parsed under proc-macro2's fallback with
            /// `span-locations`; the compiler's spans would report 0.
            pub fn line(&self) -> usize {return self.sig().fn_token.span.start().line;}

        }

        impl std::fmt::Display for FnPath {

            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

                let output = match self {

                    FnPath::Fn(_fn, path) => {

                        format!("{}::{}", path.to_str(), _fn.sig.ident.to_string())

                    },

                    FnPath::Method(impl_, _fn, path) => {

                        let mut path = path.clone();
                        let item = &impl_.trait_.as_ref();

                        match item.and_then(|(trait_path, _)| trait_path.segments.last()) {

                            Some(trait_) => {

                                let trait_ = trait_.to_token_stream();
                                let name = path.segments.pop().unwrap().to_token_stream();
                                let path = path.to_token_stream();

                                format!("{path}({trait_} for {name})::{}", _fn.sig.ident.to_token_stream().to_string())

                            },

                            None => format!("{}::{}", path.to_str(), _fn.sig.ident.to_token_stream().to_string()),

                        }

                    },

                    FnPath::TraitFn(_fn, path) => format!("{}::{}", path.to_str(), _fn.sig.ident.to_string()),

                }.replace(" ::", "::").replace(":: ", "::");

                // A top-level fn has an empty path, which would otherwise leave a leading `::`.
                return write!(f, "{}", output.trim().trim_start_matches("::"));

            }

        }

    }

    mod extensions {

        use super::*;

        impl<T> Showable for T where T: ToTokens {}
        
        impl<I> ExtIterator for I where I: Iterator {}
        impl<T> ExtType for &T where T: ExtType {fn _type(&self) -> &syn::Type {return (*self)._type();}}
        
        impl ExtPath for syn::Path {

            fn empty() -> syn::Path {

                return syn::Path {
                    leading_colon: None,
                    segments: syn::punctuated::Punctuated::new(),
                };

            }

        }

        impl ExtItem for syn::Item {fn get(&self) -> &syn::Item {return self;}}

        impl ExtItemImpl for syn::ItemImpl {

            fn get(&self) -> &syn::ItemImpl {return self;}

        }

        impl ExtType for syn::Type {fn _type(&self) -> &syn::Type {return self;}}
        impl ExtType for syn::ItemImpl {fn _type(&self) -> &syn::Type {return self.self_ty.as_ref();}}

        impl<T,E> Convert<T,E> for Result<T,E> where E: std::fmt::Debug {

            fn convert_include(self, f: impl FnOnce() -> String) -> Attempt<T> {

                return match self {

                    Ok(value) => Ok(value),

                    Err(err) => Err(format!("{}: {:?}", f(), err)),

                };

            }

        }

        impl ExtFile for syn::File {fn get(&self) -> &syn::File {return self;}}

    }

}

mod str_path {

    use super::*;
    use std::path::Path;

    #[derive(Debug, Clone)]
    pub struct StrPath {path: String, _valid_utf8: bool}

    impl StrPath {

        pub fn new(path: impl AsRef<Path>) -> Self {

            let path = path.as_ref();

            return match path.to_str() {

                Some(path) => Self {path: path.to_string(), _valid_utf8: true},
                None => Self {path: path.to_string_lossy().to_string(), _valid_utf8: false},

            };

        }

        pub fn ends_with(&self, suffix: impl AsRef<str>) -> bool {return self.path.ends_with(suffix.as_ref());}

        pub fn path(&self) -> &Path {return Path::new(&self.path);}

    }

    impl std::ops::Deref for StrPath {type Target = Path; fn deref(&self) -> &Self::Target {return self.as_ref();}}

    impl Eq for StrPath {}
    impl PartialEq for StrPath {fn eq(&self, other: &Self) -> bool {return self.path == other.path;}}

    impl std::hash::Hash for StrPath {fn hash<H: std::hash::Hasher>(&self, state: &mut H) {self.path.hash(state);}}

    impl std::fmt::Display for StrPath {fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {return write!(f, "{}", self.path);}}

    impl AsRef<str> for StrPath {fn as_ref(&self) -> &str {return &self.path;}}
    impl AsRef<Path> for StrPath {fn as_ref(&self) -> &Path {return Path::new(&self.path);}}

    impl From<&str> for StrPath {fn from(value: &str) -> Self {return Self{path: value.to_string(), _valid_utf8: true};}}
    impl From<String> for StrPath {fn from(value: String) -> Self {return Self{path: value, _valid_utf8: true};}}

    impl From<&std::path::Path> for StrPath {fn from(value: &std::path::Path) -> Self {return Self::new(value);}}
    impl From<std::path::PathBuf> for StrPath {fn from(value: std::path::PathBuf) -> Self {return Self::new(value);}}

    impl From<std::fs::DirEntry> for StrPath {fn from(value: std::fs::DirEntry) -> Self {return Self::new(value.path());}}

    impl ToTokens for StrPath {fn to_tokens(&self, tokens: &mut TokenStream2) {self.path.to_tokens(tokens);}}

}

mod syn_folder {

    use super::*;

    pub struct SynFolder{map: std::collections::HashMap<StrPath, (String, Option<syn::File>)>}

    impl SynFolder {

        pub fn new(input: impl Into<StrPath>) -> Attempt<Self> {

            let mut map = std::collections::HashMap::new();

            for path in get_files(input)? {

                if !path.ends_with(".rs") {continue;}
                
                let content = std::fs::read_to_string(&path)
                    .map_err(|err| format!("Failed to read file {}: {}", path, err))?;

                map.insert(path, (content, None));

            }

            return Ok(Self {map});

        }

        pub fn update(mut self) -> Attempt<Self> {

            for (path, (src, file)) in self.map.iter_mut() {

                *file = Some(
                    
                    syn::parse_file(src)
                        .convert_include(|| format!("Failed to parse {path}"))?

                );

            }

            return Ok(self);

        }

        pub fn iter(&self) -> impl Iterator<Item = (&StrPath, &String, syn::File)> {

            return self.map.iter().map(|(path, (src, file))| {

                (path, src, file.as_ref().unwrap().clone())

            });

        }

    }

    impl std::ops::Deref for SynFolder {type Target = std::collections::HashMap<StrPath,(String, Option<syn::File>)>; fn deref(&self) -> &Self::Target {return &self.map;}}

    impl std::fmt::Display for SynFolder {

        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {

            for (_, (_, file)) in self.map.iter() {

                if let Some(file) = file {

                    writeln!(f, "{}", file.to_str())?;

                }
                

            }

            return Ok(());

        }

    }

}
