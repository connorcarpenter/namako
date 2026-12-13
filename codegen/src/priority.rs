//! Expansion for `#[namako_engine::priority(...)]`: keep the annotated item
//! unchanged and register its test priority in the engine's `inventory`
//! listing, keyed by full module path.

use proc_macro2::TokenStream;
use quote::quote;
use syn::{ItemFn, parse2};

/// Expand one `#[priority(high|normal|low)]` application.
///
/// # Errors
///
/// Returns a compile error on an unknown priority name or a non-function
/// item: a misspelled priority must never silently schedule as `normal`.
pub(crate) fn priority(args: TokenStream, input: TokenStream) -> syn::Result<TokenStream> {
    let name: syn::Ident = parse2(args)?;
    let priority = match name.to_string().as_str() {
        "high" => quote!(::namako_engine::priority::TestPriority::High),
        "normal" => quote!(::namako_engine::priority::TestPriority::Normal),
        "low" => quote!(::namako_engine::priority::TestPriority::Low),
        other => {
            return Err(syn::Error::new(
                name.span(),
                format!("unknown priority `{other}`: expected `high`, `normal`, or `low`"),
            ));
        }
    };
    let func: ItemFn = parse2(input)?;
    let func_name = &func.sig.ident;

    Ok(quote! {
        #func

        #[automatically_derived]
        ::namako_engine::codegen::submit! {
            ::namako_engine::priority::PriorityRegistration {
                // Full module path (the libtest `--list` form), so same-named
                // tests in different modules never collide.
                test_id: ::std::concat!(
                    ::std::module_path!(),
                    "::",
                    ::std::stringify!(#func_name)
                ),
                priority: #priority,
            }
        }
    })
}
