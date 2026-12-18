//! Generated readers and writers of the postcard data format without serde
//! (ADR 0018), for server and client. The code uses `wire::…` and a
//! reader named `r`, an output buffer named `out`.

use proc_macro2::{Ident, Literal, TokenStream};
use quote::quote;

/// How a value is encoded, with the Rust names the generated code needs.
#[derive(Clone, Debug)]
pub(crate) enum Enc {
    Bool,
    /// `u64` and keys; with a name, a key newtype of the client.
    U64(Option<Ident>),
    I64,
    Str,
    /// An enum: its Rust name and variants in declaration order.
    Enum(Ident, Vec<Ident>),
    Opt(Box<Enc>),
}

/// An expression that reads a value of `e` (inside a function that
/// returns `Option`).
pub(crate) fn read(e: &Enc) -> TokenStream {
    match e {
        Enc::Bool => quote!(r.bool()?),
        Enc::U64(None) => quote!(r.u64()?),
        Enc::U64(Some(n)) => quote!(#n(r.u64()?)),
        Enc::I64 => quote!(r.i64()?),
        Enc::Str => quote!(String::from(r.str()?)),
        Enc::Enum(name, variants) => {
            let count = Literal::u32_unsuffixed(variants.len() as u32);
            let arms = variants.iter().enumerate().map(|(i, v)| {
                let i = Literal::u32_unsuffixed(i as u32);
                quote!(#i => #name::#v)
            });
            quote!(match r.variant(#count)? { #(#arms,)* _ => return None })
        }
        Enc::Opt(inner) => {
            let inner = read(inner);
            quote!(if r.option()? { Some(#inner) } else { None })
        }
    }
}

/// Statements that read and check a value of `e` without keeping it: its
/// form, but not whether a string is UTF-8. The server only copies what it
/// skips; every reader that decodes a string checks it (ADR 0020, E5).
pub(crate) fn skip(e: &Enc) -> TokenStream {
    match e {
        Enc::Bool => quote!(r.bool()?;),
        // Only the length matters: no value is put together (ADR 0021).
        Enc::U64(_) | Enc::I64 => quote!(r.skip_varint()?;),
        Enc::Str => quote!(r.skip_str()?;),
        Enc::Enum(_, variants) => {
            let count = Literal::u32_unsuffixed(variants.len() as u32);
            quote!(r.variant(#count)?;)
        }
        Enc::Opt(inner) => {
            let inner = skip(inner);
            quote!(if r.option()? { #inner })
        }
    }
}

/// Statements that write the value behind the reference `v`.
pub(crate) fn write(e: &Enc, v: TokenStream) -> TokenStream {
    match e {
        Enc::Bool => quote!(wire::put_bool(out, *#v);),
        Enc::U64(None) => quote!(wire::put_u64(out, *#v);),
        Enc::U64(Some(_)) => quote!(wire::put_u64(out, (#v).0);),
        Enc::I64 => quote!(wire::put_i64(out, *#v);),
        Enc::Str => quote!(wire::put_str(out, #v);),
        Enc::Enum(..) => quote!(wire::put_u32(out, *#v as u32);),
        Enc::Opt(inner) => {
            let inner = write(inner, quote!(x));
            quote! {
                match #v {
                    Some(x) => {
                        out.push(1);
                        #inner
                    }
                    None => out.push(0),
                }
            }
        }
    }
}

/// `impl Wire` for a struct with these fields in order.
pub(crate) fn impl_wire(name: &Ident, fields: &[(Ident, Enc)]) -> TokenStream {
    let reads = fields.iter().map(|(f, e)| {
        let r = read(e);
        quote!(#f: #r)
    });
    let writes = fields.iter().map(|(f, e)| write(e, quote!(&self.#f)));
    let (r, out) = if fields.is_empty() {
        (quote!(_r), quote!(_out))
    } else {
        (quote!(r), quote!(out))
    };
    quote! {
        impl Wire for #name {
            fn read(#r: &mut Reader<'_>) -> Option<Self> {
                Some(#name { #(#reads),* })
            }

            fn write(&self, #out: &mut Vec<u8>) {
                #(#writes)*
            }
        }
    }
}
