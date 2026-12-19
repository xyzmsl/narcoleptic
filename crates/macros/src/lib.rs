use proc_macro2::TokenStream;
use quote::quote;
use syn::{
    Attribute, Data, DeriveInput, Error, Expr, Fields, Lit, Meta, Result, parse_macro_input,
    spanned::Spanned,
};

#[proc_macro_derive(Component)]
pub fn derive_component(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    expand(reflect(&input).map(|reflect| {
        quote! {
            #reflect
            impl ::narcoleptic_ecs::Component for #name {}
        }
    }))
}

#[proc_macro_derive(Reflect)]
pub fn derive_reflect(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    expand(reflect(&input))
}

fn expand(result: Result<TokenStream>) -> proc_macro::TokenStream {
    result.unwrap_or_else(Error::into_compile_error).into()
}

fn reflect(input: &DeriveInput) -> Result<TokenStream> {
    if !input.generics.params.is_empty() {
        return Err(Error::new(
            input.generics.span(),
            "reflected types can't be generic",
        ));
    }
    let name = &input.ident;
    let body = match &input.data {
        Data::Struct(data) => match &data.fields {
            Fields::Unnamed(fields) if fields.unnamed.len() == 1 => wrapper(&fields.unnamed[0].ty),
            Fields::Unnamed(fields) => {
                return Err(Error::new(
                    fields.span(),
                    "give the fields names, or use a single unnamed field",
                ));
            }
            fields => structure(input, fields),
        },
        Data::Enum(data) => enumeration(input, data)?,
        Data::Union(_) => return Err(Error::new(name.span(), "unions can't be reflected")),
    };
    Ok(quote! {
        impl ::narcoleptic_ecs::Reflect for #name { #body }
    })
}

fn wrapper(ty: &syn::Type) -> TokenStream {
    quote! {
        const SHAPE: &'static ::narcoleptic_ecs::Shape = <#ty as ::narcoleptic_ecs::Reflect>::SHAPE;
        fn to_value(&self) -> ::narcoleptic_ecs::Value {
            ::narcoleptic_ecs::Reflect::to_value(&self.0)
        }
        fn apply(
            &mut self,
            value: ::narcoleptic_ecs::Value,
        ) -> ::std::result::Result<(), ::narcoleptic_ecs::ReflectError> {
            ::narcoleptic_ecs::Reflect::apply(&mut self.0, value)
        }
    }
}

fn structure(input: &DeriveInput, fields: &Fields) -> TokenStream {
    let type_name = input.ident.to_string();
    let idents: Vec<_> = fields.iter().filter_map(|f| f.ident.as_ref()).collect();
    let names: Vec<_> = idents.iter().map(ToString::to_string).collect();
    let docs = fields.iter().map(|f| doc(&f.attrs));
    let types = fields.iter().map(|f| &f.ty);
    quote! {
        const SHAPE: &'static ::narcoleptic_ecs::Shape = &::narcoleptic_ecs::Shape::Struct {
            name: #type_name,
            fields: &[#(::narcoleptic_ecs::Field {
                name: #names,
                doc: #docs,
                shape: <#types as ::narcoleptic_ecs::Reflect>::SHAPE,
            }),*],
            names: &[#(#names),*],
        };
        fn to_value(&self) -> ::narcoleptic_ecs::Value {
            ::narcoleptic_ecs::Value::Struct(::std::vec![
                #((#names, ::narcoleptic_ecs::Reflect::to_value(&self.#idents))),*
            ])
        }
        fn apply(
            &mut self,
            value: ::narcoleptic_ecs::Value,
        ) -> ::std::result::Result<(), ::narcoleptic_ecs::ReflectError> {
            for (name, value) in value.into_struct()? {
                let result = match name {
                    #(#names => ::narcoleptic_ecs::Reflect::apply(&mut self.#idents, value),)*
                    _ => ::std::result::Result::Err(
                        ::narcoleptic_ecs::ReflectError::new("there is no such field")
                    ),
                };
                result.map_err(|error| error.inside(name))?;
            }
            ::std::result::Result::Ok(())
        }
    }
}

fn enumeration(input: &DeriveInput, data: &syn::DataEnum) -> Result<TokenStream> {
    let type_name = input.ident.to_string();
    let mut shapes = Vec::new();
    let mut names = Vec::new();
    let mut to_value = Vec::new();
    let mut apply = Vec::new();
    for variant in &data.variants {
        let ident = &variant.ident;
        let name = ident.to_string();
        let doc = doc(&variant.attrs);
        let payload = match &variant.fields {
            Fields::Unit => {
                to_value.push(quote! {
                    Self::#ident => ::narcoleptic_ecs::Value::Enum(#name, None)
                });
                apply.push(quote! { (#name, None) => Self::#ident });
                quote!(None)
            }
            Fields::Unnamed(fields) if fields.unnamed.len() == 1 => {
                let ty = &fields.unnamed[0].ty;
                to_value.push(quote! {
                    Self::#ident(inner) => ::narcoleptic_ecs::Value::Enum(
                        #name,
                        Some(::std::boxed::Box::new(::narcoleptic_ecs::Reflect::to_value(inner))),
                    )
                });
                apply.push(quote! {
                    (#name, Some(value)) => Self::#ident(
                        <#ty as ::narcoleptic_ecs::Reflect>::from_value(*value)
                            .map_err(|error| error.inside(#name))?
                    )
                });
                quote!(Some(<#ty as ::narcoleptic_ecs::Reflect>::SHAPE))
            }
            fields => {
                return Err(Error::new(
                    fields.span(),
                    "a variant can hold at most one unnamed value, which may be a struct",
                ));
            }
        };
        shapes.push(quote! {
            ::narcoleptic_ecs::Variant { name: #name, doc: #doc, payload: #payload }
        });
        names.push(name);
    }
    Ok(quote! {
        const SHAPE: &'static ::narcoleptic_ecs::Shape = &::narcoleptic_ecs::Shape::Enum {
            name: #type_name,
            variants: &[#(#shapes),*],
            names: &[#(#names),*],
        };
        fn to_value(&self) -> ::narcoleptic_ecs::Value {
            match self { #(#to_value),* }
        }
        fn apply(
            &mut self,
            value: ::narcoleptic_ecs::Value,
        ) -> ::std::result::Result<(), ::narcoleptic_ecs::ReflectError> {
            *self = match value.into_enum()? {
                #(#apply,)*
                (name, _) => return ::std::result::Result::Err(
                    ::narcoleptic_ecs::ReflectError::new("this is not a valid choice").inside(name)
                ),
            };
            ::std::result::Result::Ok(())
        }
    })
}

fn doc(attributes: &[Attribute]) -> String {
    let lines = attributes.iter().filter_map(|attribute| {
        let Meta::NameValue(meta) = &attribute.meta else {
            return None;
        };
        match &meta.value {
            Expr::Lit(literal) if meta.path.is_ident("doc") => match &literal.lit {
                Lit::Str(text) => Some(text.value().trim().to_owned()),
                _ => None,
            },
            _ => None,
        }
    });
    lines.collect::<Vec<_>>().join(" ").trim().to_owned()
}
