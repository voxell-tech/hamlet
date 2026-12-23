//! The conventions every type of Hamlet's protocols follows, written
//! once.

use proc_macro::TokenStream;
use quote::quote;
use syn::{
    Attribute, Data, DeriveInput, Fields, GenericArgument, Meta,
    PathArguments, Type, parse_macro_input, parse_quote,
};

/// A type of a protocol: serde's and schemars' derives, and what they
/// need for it to follow the protocols' conventions.
///
/// - It derives `Clone`, `Debug`, `PartialEq`, `Serialize`,
///   `Deserialize` and `JsonSchema`. Others go in a `derive` below.
/// - It rejects a field it does not know.
/// - A field's name is in camelCase, and a variant's in kebab-case.
/// - An `Option` field is left out when it is `None`, and is never
///   `null`.
///
/// A type's or a field's own `serde` attribute on the same matter
/// takes the convention's place. A field that is always written, as
/// `null` when it is `None`, says
/// `#[serde(deserialize_with = "Option::deserialize")]`.
#[proc_macro_attribute]
pub fn wire(_: TokenStream, item: TokenStream) -> TokenStream {
    let mut item = parse_macro_input!(item as DeriveInput);
    let set = serde_keys(&item.attrs);
    let is_set = |key: &str| set.iter().any(|name| name == key);
    let mut conventions = Vec::<Attribute>::new();
    let has_fields = match &mut item.data {
        Data::Struct(data) => {
            data.fields.iter_mut().for_each(leave_out_none);
            if !is_set("rename_all") && !is_set("transparent") {
                conventions.push(
                    parse_quote!(#[serde(rename_all = "camelCase")]),
                );
            }
            true
        }
        Data::Enum(data) => {
            for variant in &mut data.variants {
                variant.fields.iter_mut().for_each(leave_out_none);
            }
            if !is_set("rename_all") {
                conventions.push(
                    parse_quote!(#[serde(rename_all = "kebab-case")]),
                );
            }
            let has_named = data
                .variants
                .iter()
                .any(|v| matches!(v.fields, Fields::Named(_)));
            if has_named {
                conventions.push(parse_quote!(
                    #[serde(rename_all_fields = "camelCase")]
                ));
            }
            data.variants
                .iter()
                .any(|v| !matches!(v.fields, Fields::Unit))
        }
        Data::Union(_) => false,
    };
    if has_fields && !is_set("transparent") {
        conventions.push(parse_quote!(#[serde(deny_unknown_fields)]));
    }
    quote! {
        #[derive(
            Clone, Debug, PartialEq, ::serde::Serialize,
            ::serde::Deserialize, ::schemars::JsonSchema,
        )]
        #(#conventions)*
        #item
    }
    .into()
}

/// Leaves `field` out when it is `None`, unless its own attributes
/// say how it is read or written.
fn leave_out_none(field: &mut syn::Field) {
    let own = ["default", "deserialize_with", "skip_serializing_if"];
    let Some(some) = option_of(&field.ty) else {
        return;
    };
    if serde_keys(&field.attrs)
        .iter()
        .any(|key| own.contains(&key.as_str()))
    {
        return;
    }
    let schema = quote!(#some).to_string();
    field.attrs.extend::<[Attribute; 2]>([
        parse_quote!(#[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::present"
        )]),
        parse_quote!(#[schemars(with = #schema)]),
    ]);
}

/// The `T` of an `Option<T>`.
fn option_of(ty: &Type) -> Option<&Type> {
    let Type::Path(path) = ty else {
        return None;
    };
    let last = path.path.segments.last()?;
    let PathArguments::AngleBracketed(arguments) = &last.arguments
    else {
        return None;
    };
    match arguments.args.first() {
        Some(GenericArgument::Type(some))
            if last.ident == "Option" =>
        {
            Some(some)
        }
        _ => None,
    }
}

/// The keys the `serde` attributes among `attrs` set.
fn serde_keys(attrs: &[Attribute]) -> Vec<String> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("serde"))
        .filter_map(|attr| {
            attr.parse_args_with(
                syn::punctuated::Punctuated::<Meta, syn::Token![,]>
                    ::parse_terminated,
            )
            .ok()
        })
        .flatten()
        .filter_map(|meta| {
            meta.path().get_ident().map(ToString::to_string)
        })
        .collect()
}
