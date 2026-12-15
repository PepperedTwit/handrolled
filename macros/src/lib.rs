//! The proc-macro half of `handrolled`: depend on `handrolled`, which re-exports
//! these macros, not on this crate directly. Generated code names `Fail` bare, so it must be in scope at
//! the call, since proc macros have no `$crate`.

extern crate proc_macro;
use proc_macro2::{*, TokenStream as TokenStream2};
use proc_macro::TokenStream;
use quote::quote;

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

/// The function names of the crate it is expanded in, as plain data: `(package, file!(), &[(file, &[(line, name)])])`.
#[proc_macro]
#[allow(non_snake_case)]
pub fn SrcScan(input: TokenStream) -> TokenStream {

    use handrolled_api::scan::*;

    let refuse = |why: &str| -> TokenStream {quote!{::core::compile_error!(#why)}.into()};

    if !input.is_empty() {return refuse("SrcScan! takes nothing");}

    let (Ok(root), Ok(package)) = (std::env::var("CARGO_MANIFEST_DIR"), std::env::var("CARGO_PKG_NAME")) else {return refuse("CARGO_MANIFEST_DIR and CARGO_PKG_NAME are not both set");};

    // Everything that leaves the scan is text and numbers: a fallback token mixed into the compiler's stream panics once the fallback is unforced.
    let table = match Table::read(package, Target::Crate(std::path::Path::new(&root)), false, false) {Ok(table) => table, Err(why) => return refuse(&why)};

    if let Some(why) = table.unread.first() {return refuse(why);}

    let files = table.files.iter().map(|rows| {

        let file = &rows.file;
        let fns = rows.fns.iter().map(|row| {let (line, name) = (Literal::u32_unsuffixed(u32::try_from(row.line).unwrap_or(u32::MAX)), &row.name); quote!{(#line, #name)}});

        quote!{(#file, &[#(#fns),*])}

    });
    let package = &table.package;

    // file!() and not Span::call_site().file(): through the library's macro_rules wrapper the call site is the wrapper's own file, while file!() is the outermost caller's, named as a Location names it.
    return quote!{(#package, ::core::file!(), &[#(#files),*])}.into();

}
