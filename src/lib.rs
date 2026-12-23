use proc_macro::TokenStream;
use syn::parse_macro_input;

/// Check if the attribute list contains a specific (skip) attribute
pub (crate) fn has_skip_attr(attrs: &[syn::Attribute], att_name:&str, tag:&str) -> bool {
    attrs.iter().any(|attr| {
        if !attr.path().is_ident(att_name) {
            return false;
        }

        let mut found = false;

        let _ = attr.parse_nested_meta(|meta| {
            if meta.path.is_ident(tag) {
                found = true;
            }
            Ok(())
        });

        found
    })
}

/// Attribute macro to print "Hello from macro!" at the start of a function
#[proc_macro_attribute]
pub fn hello(attr: TokenStream, item: TokenStream) -> TokenStream {
    println!("attr = {:?}", attr);
    let mut func = parse_macro_input!(item as syn::ItemFn);
    let stmt: syn::Stmt = syn::parse_quote! {
        println!("Hello from macro!");
    };

    func.block.stmts.insert(0, stmt);

    quote::quote!(#func).into()
}

mod ini_file_macro;
pub(crate) mod utils;

/// Attribute macro to include and parse an INI file at compile time
/// # Arguments
/// * `input` - TokenStream representing the path to the INI file.
/// 
/// # Returns
/// TokenStream containing the parsed INI file as a hash map.
#[proc_macro]
pub fn ini2hash(input: TokenStream) -> TokenStream {
    ini_file_macro::ini_file_impl(input)
}

mod is_variant;

/// Derive macro to generate is_xxx methods for enum variants
#[proc_macro_derive(GenIsEnumVariant, attributes(is_variant))]
pub fn is_enum_derive(input: TokenStream) -> TokenStream {
    is_variant::expand(input)
}

mod getter_setter;

#[proc_macro_derive(Accessors, attributes(getter, setter))]
pub fn accessors(input: TokenStream) -> TokenStream {
    getter_setter::expand(input)
}

mod get_mut;

#[proc_macro_derive(GetMut, attributes(get_mut))]
pub fn get_mut(input: TokenStream) -> TokenStream {
    get_mut::expand(input)
}

mod enum_accessor;

#[proc_macro_derive(EnumAccessors)]
pub fn enum_accessors(input: TokenStream) -> TokenStream {
    enum_accessor::enum_accessors(input)
}

mod rerun_if_change;

#[proc_macro]
pub fn rerun_if_changed(input: TokenStream) -> TokenStream {
    rerun_if_change::rerun_if_changed(input).into()
}

mod error_derive;

/// Generate `Display`, `Error`, and optional `From` implementations.
///
/// Use through `#[derive(Error)]`, not by calling this function directly.
/// Derive or implement `Debug` separately.
///
/// # Example
///
/// ```
/// use color_error_derive::Error;
/// use std::{error::Error as _, io};
///
/// #[derive(Debug, Error)]
/// enum AppError {
/// #[error("I/O failed: {0}")]
/// Io(#[from] io::Error),
/// #[error("invalid value for {field}: {value:?}")]
/// Invalid { field: String, value: String },
/// }
///
/// fn read_config(path: &str) -> Result<String, AppError> {
/// // #[from] generates the conversion used by ?.
/// Ok(std::fs::read_to_string(path)?)
/// }
///
/// let error = AppError::from(io::Error::new(io::ErrorKind::Other, "disk unavailable"));
/// assert_eq!(error.to_string(), "I/O failed:disk unavailable");
/// assert!(error.source().unwrap().is::<io::Error>());
///
/// let error = AppError::Invalid { field: "port".into(), value: "abc".into() };
/// assert_eq!(error.to_string(), "invalid value for port: \"abc\"");
/// ```
#[proc_macro_derive(Error, attributes(error, source, from))]
pub fn derive_error(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    error_derive::derive_error(input)
}