//! Expansion for `#[namako_engine::proves(...)]`: keep the annotated item
//! unchanged and register its proved clauses in the engine's
//! `inventory` listing, keyed by full module path. An anchor static
//! references the engine's claims-dump hook so the linker keeps the
//! hook (and the listing) in binaries that carry claims but call no
//! engine API.

use proc_macro2::TokenStream;
use quote::quote;
use std::sync::atomic::{AtomicUsize, Ordering};
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{ItemFn, LitStr, Token, parse2};

/// One anchor per expansion, numbered so several `#[proves]` attributes
/// (even on one function) never collide.
static ANCHOR_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// The comma-separated clause list, parsed via `Parse` so the expansion
/// needs no anonymous trait import.
struct ClauseList(Punctuated<LitStr, Token![,]>);

impl Parse for ClauseList {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        Punctuated::parse_terminated(input).map(Self)
    }
}

/// Expand one `#[proves("repo.area.1", ...)]` application.
///
/// # Errors
///
/// Returns a compile error on an empty clause list, a non-string
/// argument, or a non-function item: a `proves` with no clause claims
/// nothing and must never silently register.
pub(crate) fn proves(args: TokenStream, input: TokenStream) -> syn::Result<TokenStream> {
    let clauses = parse2::<ClauseList>(args)?.0;
    let clause_refs: Vec<&LitStr> = clauses.iter().collect();
    if clauses.is_empty() {
        return Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            "proves requires at least one clause id",
        ));
    }
    let func: ItemFn = parse2(input)?;
    let func_name = &func.sig.ident;
    let anchor = syn::Ident::new(
        &format!(
            "__namako_proves_hook_{}_{}",
            func_name,
            ANCHOR_COUNTER.fetch_add(1, Ordering::Relaxed)
        ),
        proc_macro2::Span::call_site(),
    );

    Ok(quote! {
        #func

        #[automatically_derived]
        ::namako_engine::codegen::submit! {
            ::namako_engine::proves::Registration {
                // Full module path (the libtest `--list` form), so
                // same-named tests in different modules never collide.
                test_id: ::std::concat!(
                    ::std::module_path!(),
                    "::",
                    ::std::stringify!(#func_name)
                ),
                clauses: &[#(#clause_refs),*],
            }
        }

        // Anchor: referencing the hook keeps the engine object carrying
        // the claims dump (and the inventory listing) alive in this
        // binary even when nothing calls an engine API.
        #[automatically_derived]
        #[used]
        #[doc(hidden)]
        static #anchor: extern "C" fn() = ::namako_engine::proves::claims_hook;
    })
}
