//! Procedural macros for [`auxtools`](https://docs.rs/auxtools).
//!
//! Provides the attribute macros (`hook`, `init`, `shutdown`, and
//! `runtime_handler`), `byond_ffi_fn!`, and `pin_dll!`. Do not depend on this
//! crate directly. Depend on `auxtools` instead, which re-exports and
//! documents all of these macros.
//!
//! The generated expansions reference `auxtools::...` paths directly, so these
//! macros work only in crates that depend on `auxtools` under its unrenamed
//! crate name.

mod versioned_struct;

use proc_macro::TokenStream;
use quote::{quote, quote_spanned};
use syn::{spanned::Spanned, Lit};

/// Internal attribute macro for BYOND structs whose memory layout varies across
/// builds.
///
/// Generates a concrete struct for each build layout along with accessor
/// methods that dispatch to the running build's layout. Intended solely for
/// internal use within the `auxtools` crate, because its expansion registers
/// each struct's layout setup through `crate::version::VersionedInit` and the
/// `inventory` crate.
#[doc(hidden)]
#[proc_macro_attribute]
pub fn versioned(attr: TokenStream, item: TokenStream) -> TokenStream {
	versioned_struct::versioned(attr.into(), item.into()).into()
}

fn registered(attr: TokenStream, item: TokenStream, kinds: [(&str, proc_macro2::TokenStream); 2], usage: &str) -> TokenStream {
	let func = syn::parse_macro_input!(item as syn::ItemFn);
	let func_name = &func.sig.ident;
	let kind = match syn::parse::<syn::Ident>(attr) {
		Ok(kind) => kind,
		Err(e) => return syn::Error::new(e.span(), usage).to_compile_error().into()
	};
	let Some((_, func_type)) = kinds.iter().find(|(name, _)| kind == name) else {
		return syn::Error::new(kind.span(), usage).to_compile_error().into();
	};

	let cfgs = cfg_attrs(&func.attrs);
	quote! {
		#func
		#(#cfgs)*
		auxtools::__macro_support::inventory::submit!(
			#func_type(#func_name)
		);
	}
	.into()
}

fn cfg_attrs(attrs: &[syn::Attribute]) -> Vec<&syn::Attribute> {
	attrs
		.iter()
		.filter(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
		.collect()
}

#[proc_macro_attribute]
pub fn init(attr: TokenStream, item: TokenStream) -> TokenStream {
	registered(
		attr,
		item,
		[
			("library", quote! { auxtools::__macro_support::LibraryInitFunc }),
			("world", quote! { auxtools::__macro_support::WorldInitFunc })
		],
		"expected `#[init(library)]` or `#[init(world)]`"
	)
}

#[proc_macro_attribute]
pub fn shutdown(attr: TokenStream, item: TokenStream) -> TokenStream {
	registered(
		attr,
		item,
		[
			("world", quote! { auxtools::__macro_support::WorldShutdownFunc }),
			("library", quote! { auxtools::__macro_support::LibraryShutdownFunc })
		],
		"expected `#[shutdown(world)]` or `#[shutdown(library)]`"
	)
}

#[proc_macro_attribute]
pub fn runtime_handler(attr: TokenStream, item: TokenStream) -> TokenStream {
	if let Some(extra) = proc_macro2::TokenStream::from(attr).into_iter().next() {
		return syn::Error::new(extra.span(), "`#[runtime_handler]` takes no arguments")
			.to_compile_error()
			.into();
	}
	let func = syn::parse_macro_input!(item as syn::ItemFn);
	let func_name = &func.sig.ident;
	let cfgs = cfg_attrs(&func.attrs);

	quote! {
		#func
		#(#cfgs)*
		auxtools::__macro_support::inventory::submit!(
			auxtools::__macro_support::RuntimeErrorHook(#func_name)
		);
	}
	.into()
}

#[proc_macro]
pub fn pin_dll(attr: TokenStream) -> TokenStream {
	let parsed = syn::parse::Parser::parse(
		|input: syn::parse::ParseStream| Ok((input.parse::<Option<syn::Token![unsafe]>>()?, input.parse::<syn::LitBool>()?)),
		attr
	);
	match parsed {
		Ok((_, flag)) if flag.value => quote! {}.into(),
		Ok((Some(unsafe_token), _)) => quote_spanned! {unsafe_token.span=>
			auxtools::__macro_support::inventory::submit!(unsafe { auxtools::__macro_support::unpinned() });
		}
		.into(),
		Ok((None, flag)) => syn::Error::new(flag.span(), "unpinning the DLL is unsafe: write `pin_dll!(unsafe false);`")
			.to_compile_error()
			.into(),
		Err(e) => e.to_compile_error().into()
	}
}

fn last_segment<'a>(ty: &'a syn::Type, name: &str) -> Option<&'a syn::PathArguments> {
	let syn::Type::Path(path) = ty else {
		return None;
	};
	let last = path.path.segments.last()?;
	(path.qself.is_none() && last.ident == name).then_some(&last.arguments)
}

fn is_named(ty: &syn::Type, name: &str) -> bool {
	last_segment(ty, name).is_some_and(syn::PathArguments::is_none)
}

fn is_option_of(ty: &syn::Type, name: &str) -> bool {
	let Some(syn::PathArguments::AngleBracketed(arguments)) = last_segment(ty, "Option") else {
		return false;
	};
	matches!(arguments.args.first(), Some(syn::GenericArgument::Type(inner)) if arguments.args.len() == 1 && is_named(inner, name))
}

fn is_str_ref(ty: &syn::Type) -> bool {
	matches!(ty, syn::Type::Reference(reference) if reference.mutability.is_none() && is_named(&reference.elem, "str"))
}

fn is_str_slice(ty: &syn::Type) -> bool {
	let syn::Type::Reference(reference) = ty else {
		return false;
	};
	matches!(&*reference.elem, syn::Type::Slice(slice) if is_str_ref(&slice.elem)) && reference.mutability.is_none()
}

#[proc_macro]
pub fn byond_ffi_fn(item: TokenStream) -> TokenStream {
	let func = syn::parse_macro_input!(item as syn::ItemFn);
	let name = &func.sig.ident;
	let body = &func.block;
	let output = match &func.sig.output {
		syn::ReturnType::Default => quote! { () },
		syn::ReturnType::Type(_, ty) => quote! { #ty }
	};

	let mut bindings = vec![];
	let mut needs_byond = false;
	let mut position = 0usize;
	let count = func.sig.inputs.len();
	for (index, input) in func.sig.inputs.iter().enumerate() {
		let syn::FnArg::Typed(arg) = input else {
			return syn::Error::new(input.span(), "a byond_ffi_fn cannot take `self`")
				.to_compile_error()
				.into();
		};
		let pat = &arg.pat;
		let ty = &arg.ty;
		if is_named(ty, "Byond") {
			needs_byond = true;
			bindings.push(quote! {
				let #pat = __byond?;
			});
		} else if is_option_of(ty, "Byond") {
			needs_byond = true;
			bindings.push(quote! { let #pat: #ty = __byond; });
		} else if is_str_ref(ty) {
			bindings.push(quote! { let #pat: &str = __args.get(#position).map_or("", ::std::string::String::as_str); });
			position += 1;
		} else if is_str_slice(ty) && index + 1 == count {
			bindings.push(quote! {
				let __rest: Vec<&str> = __args.get(#position..).unwrap_or(&[]).iter().map(::std::string::String::as_str).collect();
				let #pat: &[&str] = &__rest;
			});
		} else {
			return syn::Error::new(
				ty.span(),
				"a byond_ffi_fn parameter must be `&str`, `Byond`, `Option<Byond>`, or a last `&[&str]` for the remaining arguments"
			)
			.to_compile_error()
			.into();
		}
	}
	let byond = needs_byond.then(|| quote! { let __byond = auxtools::Byond::try_new().ok(); });

	let attrs = &func.attrs;
	quote! {
		#(#attrs)*
		#[unsafe(no_mangle)]
		unsafe extern "C" fn #name(
			__argc: ::std::os::raw::c_int,
			__argv: *const *const ::std::os::raw::c_char
		) -> *const ::std::os::raw::c_char {
			fn __call(__args: &[::std::string::String]) -> ::std::option::Option<::std::vec::Vec<u8>> {
				#byond
				#(#bindings)*
				let __run = || -> #output #body;
				auxtools::catch_panic(__run).ok().and_then(auxtools::__macro_support::FfiOutput::into_bytes)
			}
			let __returned = __call(&unsafe { auxtools::__macro_support::parse_args(__argc, __argv) });
			unsafe { auxtools::__macro_support::byond_return(__returned) }
		}
	}
	.into()
}

enum Binding {
	Byond,
	Src,
	Usr,
	Args,
	Argument(usize)
}

fn take_marker(attrs: &mut Vec<syn::Attribute>) -> Result<Option<Binding>, syn::Error> {
	let mut found = None;
	let mut kept = vec![];
	for attr in attrs.drain(..) {
		let marker = if attr.path().is_ident("src") {
			Some(Binding::Src)
		} else if attr.path().is_ident("usr") {
			Some(Binding::Usr)
		} else if attr.path().is_ident("args") {
			Some(Binding::Args)
		} else {
			None
		};
		match marker {
			Some(_) if !matches!(attr.meta, syn::Meta::Path(_)) => {
				return Err(syn::Error::new(attr.span(), "`#[src]`, `#[usr]` and `#[args]` take no arguments"))
			}
			Some(_) if found.is_some() => {
				return Err(syn::Error::new(
					attr.span(),
					"a hook parameter can have only one of `#[src]`, `#[usr]` and `#[args]`"
				))
			}
			Some(marker) => found = Some(marker),
			None => kept.push(attr)
		}
	}
	*attrs = kept;
	Ok(found)
}

fn is_value_slice(ty: &syn::Type) -> bool {
	let syn::Type::Reference(reference) = ty else {
		return false;
	};
	reference.mutability.is_none() && matches!(&*reference.elem, syn::Type::Slice(slice) if is_named(&slice.elem, "Value"))
}

fn hook_impl(attr: TokenStream, item: TokenStream) -> Result<proc_macro2::TokenStream, syn::Error> {
	let mut input: syn::ItemFn = syn::parse(item)?;
	let proc: Option<syn::Lit> = syn::parse(attr)?;
	let func_name = input.sig.ident.clone();

	let path = match &proc {
		Some(Lit::Str(path)) => Some(path.value()),
		Some(other) => return Err(syn::Error::new(other.span(), "a hook's path must be a string literal")),
		None => None
	};
	if !input.sig.generics.params.is_empty() || input.sig.asyncness.is_some() || input.sig.variadic.is_some() {
		return Err(syn::Error::new(input.sig.span(), "a hook cannot be generic, async or variadic"));
	}

	let returned = match &input.sig.output {
		syn::ReturnType::Default => quote! { auxtools::DMResult<auxtools::Value> },
		syn::ReturnType::Type(_, ty) if last_segment(ty, "DMResult").is_some() => quote! { #ty },
		syn::ReturnType::Type(_, ty) => return Err(syn::Error::new(ty.span(), "a hook must return `DMResult<T>`, or have no return type"))
	};

	let mut bindings = vec![];
	let mut positional = 0usize;
	for input in input.sig.inputs.iter_mut() {
		let syn::FnArg::Typed(arg) = input else {
			return Err(syn::Error::new(input.span(), "a hook cannot take `self`"));
		};
		let binding = match take_marker(&mut arg.attrs)? {
			Some(Binding::Args) if !is_value_slice(&arg.ty) => return Err(syn::Error::new(arg.ty.span(), "`#[args]` must be `&[Value]`")),
			Some(marker) => marker,
			None if is_named(&arg.ty, "Byond") => Binding::Byond,
			None => {
				positional += 1;
				Binding::Argument(positional)
			}
		};
		let name = match &*arg.pat {
			syn::Pat::Ident(ident) => ident.ident.to_string(),
			syn::Pat::Wild(_) => "_".to_owned(),
			other => return Err(syn::Error::new(other.span(), "a hook parameter must be a name or `_`"))
		};
		bindings.push((binding, name, arg.ty.clone()));
	}

	let path_text = match &path {
		Some(path) => quote! { #path },
		None => quote! { __call.proc_path() }
	};
	let mut values = vec![];
	for (binding, name, ty) in &bindings {
		let convert = |source: proc_macro2::TokenStream, what: proc_macro2::TokenStream| {
			quote! {
				<#ty as auxtools::FromValue>::from_value(#source).map_err(|e| {
					auxtools::Error::new(e.kind(), format!("{}: {}: {}", #path_text, #what, e.message()))
				})?
			}
		};
		values.push(match binding {
			Binding::Byond => quote! { __byond },
			Binding::Args => quote! { __call.args() },
			Binding::Src => convert(quote! { __call.src() }, quote! { "src" }),
			Binding::Usr => convert(quote! { __call.usr() }, quote! { "usr" }),
			Binding::Argument(n) => {
				let index = n - 1;
				convert(
					quote! { __call.args().get(#index).unwrap_or(&__null) },
					quote! { format!("argument {} ({})", #n, #name) }
				)
			}
		});
	}
	let null = (positional > 0).then(|| quote! { let __null = __byond.null(); });

	let attrs = std::mem::take(&mut input.attrs);
	let cfgs = cfg_attrs(&attrs);
	let cthook = path.as_ref().map(|path| {
		quote! {
			#(#cfgs)*
			auxtools::__macro_support::inventory::submit!({
				auxtools::__macro_support::CompileTimeHook { proc_path: #path, hook: #func_name }
			});
		}
	});

	let vis = std::mem::replace(&mut input.vis, syn::Visibility::Inherited);
	input.sig.output = syn::parse2(quote! { -> #returned })?;
	Ok(quote! {
		#cthook
		#(#attrs)*
		#vis fn #func_name(__byond: auxtools::Byond, __call: &auxtools::HookCall) -> auxtools::DMResult<auxtools::Value> {
			#input
			#null
			let __returned = #func_name(#(#values),*)?;
			auxtools::IntoValue::into_value(__returned, __byond)
		}
	})
}

#[proc_macro_attribute]
pub fn hook(attr: TokenStream, item: TokenStream) -> TokenStream {
	match hook_impl(attr, item) {
		Ok(code) => code.into(),
		Err(e) => e.to_compile_error().into()
	}
}
