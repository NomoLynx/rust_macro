use proc_macro::TokenStream;
use quote::quote;
use syn::{Data, DeriveInput, parse_macro_input};
use syn::Visibility;

use crate::has_skip_attr;
use crate::utils::*;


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
        _ => return quote! {
            compile_error!("GetMut can only be derived for structs");
        }.into(),
    };

    let methods = fields.iter().filter_map(|f| {
        if matches!(f.vis, Visibility::Public(_)) {
            return None;
        }

        if has_skip_attr(&f.attrs, "get_mut", "skip") {
            return None;
        }

        let field = f.ident.as_ref()?;
        let ty = &f.ty;

        let r = create_mut_getters(&vec![(field.clone(), ty.clone())]);
        Some(r)
    });

    quote! {
        impl #impl_generics #name #ty_generics #where_clause {
            #(#methods)*
        }
    }
    .into()
}
