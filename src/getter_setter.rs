use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, DeriveInput, Data};

use crate::{has_skip_attr, utils::*};

/// Derive macro to generate getter and setter methods for struct fields, excluding public fields
pub (crate) fn expand(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let DeriveInput {
        ident: name,
        generics,
        data,
        ..
    } = input;
    let (impl_generics, ty_generics, where_clause) =
        generics.split_for_impl();

    let fields = match data {
        Data::Struct(s) => s.fields,
        _ => {
            return syn::Error::new_spanned(
                name,
                "Accessors can only be derived for structs",
            )
            .to_compile_error()
            .into();
        }
    };

    let methods = fields.iter().filter_map(|f| {
        if matches!(f.vis, syn::Visibility::Public(_)) {
            return None;
        }

        let field = f.ident.as_ref()?;
        let ty = &f.ty;
        let getter = create_getters(& vec![(field.clone(), ty.clone())]);

        let setter_name =
            syn::Ident::new(&format!("set_{}", field), field.span());

        let setter = quote! {
            pub fn #setter_name(&mut self, value: #ty) {
                self.#field = value;
            }
        };

        let skip_getter = has_skip_attr(&f.attrs, "getter", "skip");
        let skip_setter = has_skip_attr(&f.attrs, "setter", "skip");

        match (skip_getter, skip_setter) {
            (true, true) => return None,
            (true, false) => Some(quote! { #setter }),
            (false, true) => Some(quote! { #getter }),
            (false, false) => Some(quote! { #getter #setter }),
        }
    });

    quote! {
        impl #impl_generics #name #ty_generics #where_clause {
            #(#methods)*
        }
    }
    .into()
}
