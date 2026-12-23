//! Parsing, validation, code generation, and tests for the Error derive macro.

use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{
    Attribute, Data, DeriveInput, Expr, Fields, GenericArgument, Generics, Ident, Index, LitStr,
    Member, PathArguments, Token, Type, WherePredicate,
    parse::{Parse, ParseStream},
    parse_macro_input, parse_quote,
    spanned::Spanned,
};

pub(super) fn derive_error(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}

enum Message {
    Transparent,
    Format {
        literal: LitStr,
        arguments: Vec<Argument>,
    },
}

struct Argument {
    name: Option<Ident>,
    expression: Expr,
}

impl Parse for Message {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        if input.peek(Ident) {
            let ident: Ident = input.parse()?;
            if ident != "transparent" || !input.is_empty() {
                return Err(syn::Error::new(
                    ident.span(),
                    "expected a string literal or transparent",
                ));
            }
            return Ok(Self::Transparent);
        }
        let literal = input.parse()?;
        let mut arguments = Vec::new();
        while !input.is_empty() {
            input.parse::<Token![,]>()?;
            if input.is_empty() {
                break;
            }
            let name = if input.peek(Ident) && input.peek2(Token![=]) {
                let name = input.parse()?;
                input.parse::<Token![=]>()?;
                Some(name)
            } else {
                None
            };
            arguments.push(Argument {
                name,
                expression: input.parse()?,
            });
        }
        Ok(Self::Format { literal, arguments })
    }
}

fn display(
    message: &Message,
    fields: &[Field<'_>],
    formatter: &Ident,
) -> syn::Result<(TokenStream, Vec<WherePredicate>)> {
    let Message::Format { literal, arguments } = message else {
        let binding = &fields[0].binding;
        let ty = fields[0].ty;
        return Ok((
            quote!(::core::fmt::Display::fmt(#binding, #formatter)),
            vec![parse_quote!(#ty: ::core::fmt::Display)],
        ));
    };

    let mut bounds = Vec::new();
    let mut inferred = Vec::new();
    let mut rewritten = String::new();
    let text = literal.value();
    let mut chars = text.chars().peekable();
    let mut implicit_index = 0;
    let mut alias_index = 0;
    let explicit_positions = arguments.iter().any(|argument| argument.name.is_none());
    while let Some(ch) = chars.next() {
        if ch == '}' {
            if chars.next() != Some('}') {
                return Err(syn::Error::new_spanned(
                    literal,
                    "unmatched closing brace in error message",
                ));
            }
            rewritten.push_str("}}");
        } else if ch != '{' {
            rewritten.push(ch);
        } else if chars.peek() == Some(&'{') {
            chars.next();
            rewritten.push_str("{{");
        } else {
            let mut placeholder = String::new();
            loop {
                match chars.next() {
                    Some('}') => break,
                    Some(ch) => placeholder.push(ch),
                    None => {
                        return Err(syn::Error::new_spanned(
                            literal,
                            "unclosed placeholder in error message",
                        ));
                    }
                }
            }
            let (key, spec) = placeholder.split_once(':').unwrap_or((&placeholder, ""));
            let key = key.trim();
            let position = if key.is_empty() {
                let position = implicit_index;
                implicit_index += 1;
                Some(position)
            } else {
                key.parse::<usize>().ok()
            };
            let explicit = (explicit_positions && position.is_some())
                || arguments.iter().any(|argument| {
                    argument
                        .name
                        .as_ref()
                        .map(|name| name == key)
                        .unwrap_or(false)
                });
            if explicit {
                rewritten.push('{');
                rewritten.push_str(&placeholder);
                rewritten.push('}');
                continue;
            }
            let field = match position {
                Some(index) => fields.get(index),
                None => fields
                    .iter()
                    .find(|field| field.binding.to_string().trim_start_matches("r#") == key),
            }
            .ok_or_else(|| {
                syn::Error::new_spanned(literal, format!("unknown error field {{{key}}}"))
            })?;
            if spec.contains('$') || spec.contains('*') {
                return Err(syn::Error::new_spanned(
                    literal,
                    "dynamic width/precision requires explicit format arguments",
                ));
            }
            let alias = loop {
                let candidate = format_ident!("__color_error_arg{alias_index}");
                alias_index += 1;
                if !arguments
                    .iter()
                    .any(|argument| argument.name.as_ref() == Some(&candidate))
                {
                    break candidate;
                }
            };
            let binding = &field.binding;
            // write! borrows its arguments. Remove the match binding's extra reference,
            // particularly for Pointer, whose reference impl would print the field's address.
            inferred.push(quote!(#alias = *#binding));
            let ty = field.ty;
            let trait_name = if spec.ends_with('?') {
                "Debug"
            } else if spec.ends_with('x') {
                "LowerHex"
            } else if spec.ends_with('X') {
                "UpperHex"
            } else if spec.ends_with('o') {
                "Octal"
            } else if spec.ends_with('b') {
                "Binary"
            } else if spec.ends_with('p') {
                "Pointer"
            } else if spec.ends_with('e') {
                "LowerExp"
            } else if spec.ends_with('E') {
                "UpperExp"
            } else {
                "Display"
            };
            let trait_name = Ident::new(trait_name, literal.span());
            bounds.push(parse_quote!(#ty: ::core::fmt::#trait_name));
            rewritten.push('{');
            rewritten.push_str(&alias.to_string());
            if placeholder.contains(':') {
                rewritten.push(':');
                rewritten.push_str(spec);
            }
            rewritten.push('}');
        }
    }
    let literal = LitStr::new(&rewritten, literal.span());
    let arguments = arguments.iter().map(|argument| {
        let expression = &argument.expression;
        match &argument.name {
            Some(name) => quote!(#name = #expression),
            None => quote!(#expression),
        }
    });
    Ok((
        quote!(::core::write!(#formatter, #literal #(, #arguments)* #(, #inferred)*)),
        bounds,
    ))
}

struct Field<'a> {
    member: Member,
    binding: Ident,
    ty: &'a Type,
    source: bool,
    from: bool,
}

struct Case<'a> {
    variant: Option<&'a Ident>,
    fields: &'a Fields,
    parsed: Vec<Field<'a>>,
    message: Message,
    source: Option<usize>,
    from: Option<usize>,
}

fn marker(attrs: &[Attribute], name: &str) -> syn::Result<bool> {
    let mut found = false;
    for attr in attrs.iter().filter(|attr| attr.path().is_ident(name)) {
        if found {
            return Err(syn::Error::new_spanned(
                attr,
                format!("duplicate #[{name}]"),
            ));
        }
        if !matches!(attr.meta, syn::Meta::Path(_)) {
            return Err(syn::Error::new_spanned(
                attr,
                format!("expected #[{name}] without arguments"),
            ));
        }
        found = true;
    }
    Ok(found)
}

fn reject_attrs(attrs: &[Attribute], names: &[&str], location: &str) -> syn::Result<()> {
    for attr in attrs {
        if names.iter().any(|name| attr.path().is_ident(name)) {
            return Err(syn::Error::new_spanned(
                attr,
                format!("this attribute is not supported on {location}"),
            ));
        }
    }
    Ok(())
}

impl<'a> Case<'a> {
    fn new(
        variant: Option<&'a Ident>,
        fields: &'a Fields,
        attrs: &[Attribute],
        span: proc_macro2::Span,
    ) -> syn::Result<Self> {
        reject_attrs(attrs, &["source", "from"], "types or variants")?;
        let messages: Vec<_> = attrs
            .iter()
            .filter(|attr| attr.path().is_ident("error"))
            .collect();
        if messages.len() != 1 {
            return Err(syn::Error::new(
                span,
                "expected exactly one #[error(\"message\")] or #[error(transparent)]",
            ));
        }
        let message = messages[0].parse_args::<Message>()?;
        let mut parsed = Vec::new();
        for (index, field) in fields.iter().enumerate() {
            reject_attrs(&field.attrs, &["error"], "fields")?;
            parsed.push(Field {
                member: field
                    .ident
                    .clone()
                    .map(Member::Named)
                    .unwrap_or_else(|| Member::Unnamed(Index::from(index))),
                binding: field
                    .ident
                    .clone()
                    .unwrap_or_else(|| format_ident!("_{index}")),
                ty: &field.ty,
                source: marker(&field.attrs, "source")?,
                from: marker(&field.attrs, "from")?,
            });
        }
        let froms: Vec<_> = parsed.iter().enumerate().filter(|(_, f)| f.from).collect();
        if froms.len() > 1 {
            return Err(syn::Error::new(span, "only one #[from] field is allowed"));
        }
        let from = froms.first().map(|(index, _)| *index);
        if from.is_some() && parsed.len() != 1 {
            return Err(syn::Error::new(
                span,
                "#[from] requires exactly one field; construct errors with extra context manually",
            ));
        }
        let sources: Vec<_> = parsed
            .iter()
            .enumerate()
            .filter(|(_, f)| f.source || f.from)
            .collect();
        if sources.len() > 1 {
            return Err(syn::Error::new(span, "only one source field is allowed"));
        }
        let source = sources.first().map(|(index, _)| *index).or_else(|| {
            parsed
                .iter()
                .position(|field| matches!(&field.member, Member::Named(name) if name == "source"))
        });
        if matches!(message, Message::Transparent) {
            if parsed.len() != 1 {
                return Err(syn::Error::new(
                    span,
                    "transparent errors require exactly one field",
                ));
            }
            if parsed[0].source || option_inner(parsed[0].ty).is_some() {
                return Err(syn::Error::new(
                    span,
                    "transparent fields cannot be optional or marked #[source]",
                ));
            }
        }
        Ok(Self {
            variant,
            fields,
            parsed,
            message,
            source,
            from,
        })
    }

    fn constructor(&self) -> TokenStream {
        match self.variant {
            Some(variant) => quote!(Self::#variant),
            None => quote!(Self),
        }
    }

    fn pattern(&self) -> TokenStream {
        let constructor = self.constructor();
        let bindings = self.parsed.iter().map(|field| &field.binding);
        match self.fields {
            Fields::Named(_) => quote!(#constructor { #(#bindings),* }),
            Fields::Unnamed(_) => quote!(#constructor(#(#bindings),*)),
            Fields::Unit => constructor,
        }
    }

    fn source_type(&self) -> Option<&Type> {
        if matches!(self.message, Message::Transparent) {
            Some(self.parsed[0].ty)
        } else {
            self.source.map(|index| {
                let ty = self.parsed[index].ty;
                option_inner(ty).unwrap_or(ty)
            })
        }
    }

    fn source_body(&self) -> TokenStream {
        if matches!(self.message, Message::Transparent) {
            let field = &self.parsed[0];
            let binding = &field.binding;
            let value = error_reference(binding, field.ty);
            // Transparent wrappers expose the wrapped error's source, not the wrapper's field.
            return quote!(::std::error::Error::source(#value));
        }
        let Some(index) = self.source else {
            return quote!(::core::option::Option::None);
        };
        let field = &self.parsed[index];
        let binding = &field.binding;
        if let Some(inner) = option_inner(field.ty) {
            let value = error_reference(binding, inner);
            quote! {
            match #binding.as_ref() {
            ::core::option::Option::Some(#binding) =>
            ::core::option::Option::Some(#value as &(dyn ::std::error::Error + 'static)),
            ::core::option::Option::None => ::core::option::Option::None,
            }
            }
        } else {
            let value = error_reference(binding, field.ty);
            quote!(::core::option::Option::Some(#value as &(dyn ::std::error::Error + 'static)))
        }
    }

    fn from_impl(&self, name: &Ident, generics: &Generics) -> Option<TokenStream> {
        let field = &self.parsed[self.from?];
        let ty = option_inner(field.ty).unwrap_or(field.ty);
        let value = if option_inner(field.ty).is_some() {
            quote!(::core::option::Option::Some(__color_error_value))
        } else {
            quote!(__color_error_value)
        };
        let constructor = self.constructor();
        let body = match self.fields {
            Fields::Named(_) => {
                let member = &field.member;
                quote!(#constructor { #member: #value })
            }
            Fields::Unnamed(_) => quote!(#constructor(#value)),
            Fields::Unit => unreachable!(),
        };
        let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
        Some(quote! {
        impl #impl_generics ::core::convert::From<#ty> for #name #ty_generics #where_clause {
        fn from(__color_error_value: #ty) -> Self { #body }
        }
        })
    }
}

// Only recognize the standard spellings: aliases need explicit bounds / manual conversions.
fn type_argument<'a>(ty: &'a Type, name: &str, module: &str) -> Option<&'a Type> {
    let Type::Path(path) = ty else { return None };
    if path.qself.is_some() {
        return None;
    }
    let segments: Vec<_> = path.path.segments.iter().collect();
    let segment = *segments.last()?;
    if segment.ident != name {
        return None;
    }
    if segments.len() != 1
        && !(segments.len() == 3
            && (segments[0].ident == "std"
                || segments[0].ident == "core"
                || segments[0].ident == "alloc")
            && segments[1].ident == module)
    {
        return None;
    }
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return None;
    };
    if args.args.len() != 1 {
        return None;
    }
    match args.args.first()? {
        GenericArgument::Type(inner) => Some(inner),
        _ => None,
    }
}

fn option_inner(ty: &Type) -> Option<&Type> {
    type_argument(ty, "Option", "option")
}

fn error_target(ty: &Type) -> &Type {
    type_argument(ty, "Box", "boxed")
        .or_else(|| type_argument(ty, "Arc", "sync"))
        .or_else(|| type_argument(ty, "Rc", "rc"))
        .unwrap_or(ty)
}

fn error_reference(binding: &Ident, ty: &Type) -> TokenStream {
    if !std::ptr::eq(ty, error_target(ty)) {
        quote!(&**#binding)
    } else {
        quote!(#binding)
    }
}

// Concrete types are checked by generated method bodies, not redundant predicates.
// Predicates mentioning the derived type itself would create recursive trait bounds.
fn bound_requirements(ty: &Type, generics: &Generics, name: &Ident) -> (bool, bool) {
    use syn::visit::Visit;

    struct References<'a> {
        generics: &'a Generics,
        name: &'a Ident,
        generic: bool,
        recursive: bool,
    }

    impl<'ast> Visit<'ast> for References<'_> {
        fn visit_path(&mut self, path: &'ast syn::Path) {
            for segment in &path.segments {
                self.recursive |= segment.ident == *self.name || segment.ident == "Self";
                self.generic |= self.generics.params.iter().any(|param| match param {
                    syn::GenericParam::Type(param) => segment.ident == param.ident,
                    syn::GenericParam::Const(param) => segment.ident == param.ident,
                    syn::GenericParam::Lifetime(_) => false,
                });
            }
            syn::visit::visit_path(self, path);
        }

        fn visit_lifetime(&mut self, lifetime: &'ast syn::Lifetime) {
            self.generic |= self
                .generics
                .lifetimes()
                .any(|param| param.lifetime == *lifetime);
        }
    }

    let mut references = References {
        generics,
        name,
        generic: false,
        recursive: false,
    };
    references.visit_type(ty);
    (references.generic, references.recursive)
}

fn expand(input: &DeriveInput) -> syn::Result<TokenStream> {
    let name = &input.ident;
    let cases = match &input.data {
        Data::Struct(data) => vec![Case::new(None, &data.fields, &input.attrs, input.span())?],
        Data::Enum(data) => {
            reject_attrs(
                &input.attrs,
                &["error", "source", "from"],
                "enum containers",
            )?;
            data.variants
                .iter()
                .map(|variant| {
                    Case::new(
                        Some(&variant.ident),
                        &variant.fields,
                        &variant.attrs,
                        variant.span(),
                    )
                })
                .collect::<syn::Result<Vec<_>>>()?
        }
        Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                name,
                "Error cannot be derived for unions",
            ));
        }
    };
    let formatter = Ident::new("__color_error_formatter", proc_macro2::Span::mixed_site());
    let mut display_generics = input.generics.clone();
    let mut display_arms = Vec::new();
    let mut source_arms = Vec::new();
    let mut from_impls = Vec::new();
    let mut from_types = std::collections::HashSet::new();
    for case in &cases {
        let pattern = case.pattern();
        let (body, bounds) = display(&case.message, &case.parsed, &formatter)?;
        for bound in bounds {
            if let WherePredicate::Type(predicate) = &bound {
                let (generic, recursive) =
                    bound_requirements(&predicate.bounded_ty, &input.generics, name);
                if generic && !recursive {
                    display_generics.make_where_clause().predicates.push(bound);
                }
            }
        }
        display_arms.push(quote!(#pattern => { #body }));
        let source = case.source_body();
        source_arms.push(quote!(#pattern => { #source }));
        if let Some(index) = case.from {
            let ty = option_inner(case.parsed[index].ty).unwrap_or(case.parsed[index].ty);
            if !from_types.insert(quote!(#ty).to_string()) {
                return Err(syn::Error::new_spanned(ty, "duplicate #[from] source type"));
            }
        }
        if let Some(from) = case.from_impl(name, &input.generics) {
            from_impls.push(from);
        }
    }
    let mut error_generics = display_generics.clone();
    // The caller derives Debug. This bound avoids imposing unnecessary bounds on unused T.
    error_generics
        .make_where_clause()
        .predicates
        .push(parse_quote!(Self: ::core::fmt::Debug));
    for case in &cases {
        if let Some(ty) = case.source_type() {
            let target = error_target(ty);
            let (generic, recursive) = bound_requirements(target, &input.generics, name);
            if !generic && !recursive {
                continue;
            }
            let transparent = matches!(case.message, Message::Transparent);
            if recursive && transparent {
                continue;
            }
            let bound: WherePredicate = if recursive {
                parse_quote!(#target: 'static)
            } else if transparent {
                parse_quote!(#target: ::std::error::Error)
            } else {
                parse_quote!(#target: ::std::error::Error + 'static)
            };
            error_generics.make_where_clause().predicates.push(bound);
        }
    }
    let (display_impl, ty_generics, display_where) = display_generics.split_for_impl();
    let (error_impl, _, error_where) = error_generics.split_for_impl();
    // A reference to an uninhabited enum is inhabited; dereference for the empty match.
    let receiver = if cases.is_empty() {
        quote!(*self)
    } else {
        quote!(self)
    };
    Ok(quote! {
    impl #display_impl ::core::fmt::Display for #name #ty_generics #display_where {
    #[allow(unused_variables)]
    fn fmt(&self, #formatter: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
    match #receiver { #(#display_arms),* }
    }
    }
    impl #error_impl ::std::error::Error for #name #ty_generics #error_where {
    #[allow(unused_variables)]
    fn source(&self) -> ::core::option::Option<&(dyn ::std::error::Error + 'static)> {
    match #receiver { #(#source_arms),* }
    }
    }
    #(#from_impls)*
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rejects(input: TokenStream, expected: &str) {
        let input = syn::parse2::<DeriveInput>(input).unwrap();
        let error = expand(&input).unwrap_err();
        assert!(
            error.to_string().contains(expected),
            "unexpected diagnostic: {error}"
        );
    }

    #[test]
    fn rejects_missing_duplicate_and_misplaced_attributes() {
        rejects(
            quote!(
                struct Missing;
            ),
            "expected exactly one",
        );
        rejects(
            quote!(
                #[error("a")]
                #[error("b")]
                struct Duplicate;
            ),
            "expected exactly one",
        );
        rejects(
            quote!(
                #[error("a")]
                enum Container {
                    A,
                }
            ),
            "enum containers",
        );
        rejects(
            quote!(
                #[error("a")]
                #[from]
                struct Bad;
            ),
            "types or variants",
        );
        rejects(
            quote!(
                #[error("a")]
                struct Bad(#[error("b")] u8);
            ),
            "fields",
        );
        rejects(quote!(union Bad { a: u8 }), "unions");
    }

    #[test]
    fn rejects_invalid_sources_and_conversions() {
        rejects(
            quote!(
                #[error("a")]
                struct Bad(
                    #[source]
                    #[source]
                    E,
                );
            ),
            "duplicate #[source]",
        );
        rejects(
            quote!(
                #[error("a")]
                struct Bad(#[source(false)] E);
            ),
            "without arguments",
        );
        rejects(
            quote!(
                #[error("a")]
                struct Bad(
                    #[from]
                    #[from]
                    E,
                );
            ),
            "duplicate #[from]",
        );
        rejects(
            quote!(
                #[error("a")]
                struct Bad(#[from] E, #[from] F);
            ),
            "only one #[from]",
        );
        rejects(
            quote!(
                #[error("a")]
                struct Bad(#[source] E, #[source] F);
            ),
            "only one source",
        );
        rejects(
            quote!(
                #[error("a")]
                struct Bad(#[from] E, u8);
            ),
            "exactly one field",
        );
        rejects(
            quote!(
                enum Bad {
                    #[error("a")]
                    A(#[from] E),
                    #[error("b")]
                    B(#[from] E),
                }
            ),
            "duplicate #
[from] source type",
        );
    }

    #[test]
    fn rejects_invalid_transparent_errors() {
        rejects(
            quote!(
                #[error(transparent)]
                struct Bad;
            ),
            "exactly one field",
        );
        rejects(
            quote!(
                #[error(transparent)]
                struct Bad(E, F);
            ),
            "exactly one field",
        );
        rejects(
            quote!(
                #[error(transparent)]
                struct Bad(Option<E>);
            ),
            "cannot be optional",
        );
        rejects(
            quote!(
                #[error(transparent)]
                struct Bad(#[source] E);
            ),
            "marked #[source]",
        );
    }

    #[test]
    fn rejects_invalid_messages() {
        rejects(
            quote!(
                #[error("{missing}")]
                struct Bad;
            ),
            "unknown error field",
        );
        rejects(
            quote!(
                #[error("{3}")]
                struct Bad(u8);
            ),
            "unknown error field",
        );
        rejects(
            quote!(
                #[error("{")]
                struct Bad;
            ),
            "unclosed placeholder",
        );
        rejects(
            quote!(
                #[error("}")]
                struct Bad;
            ),
            "unmatched closing brace",
        );
        rejects(
            quote!(
                #[error("{0:1$}")]
                struct Bad(u8, usize);
            ),
            "dynamic width/precision",
        );
        rejects(
            quote!(
                #[error(unknown)]
                struct Bad;
            ),
            "string literal or transparent",
        );
    }
}
