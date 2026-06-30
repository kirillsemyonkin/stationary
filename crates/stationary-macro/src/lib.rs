mod lazy_map;
mod util;

use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;

use proc_macro2::Span;
use proc_macro2::TokenStream;
use quote::format_ident;
use quote::quote;
use syn::Expr;
use syn::ExprField;
use syn::FnArg;
use syn::ItemFn;
use syn::LitStr;
use syn::Signature;
use syn::parse_macro_input;
use syn::parse_quote;
use syn::spanned::Spanned;

use crate::util::Save;
use crate::util::StrRegexUtil;
use crate::util::TriState;
use crate::util::TriState::Bad;
use crate::util::TriState::Good;
use crate::util::regex;

mod syn {
    pub use ::syn::*;

    pub type TriState<T> = crate::util::TriState<T, syn::Error>;
}

macro_rules! t {
    ($t:expr) => {{
        let t = $t;
        if !$crate::util::Triable::is_valid(&t) {
            return $crate::util::Triable::map_invalid(t);
        }
        $crate::util::Triable::unwrap(t)
    }};
}

#[proc_macro_attribute]
pub fn component(
    _attr: proc_macro::TokenStream,
    item: proc_macro::TokenStream,
) -> proc_macro::TokenStream {
    let item = parse_macro_input!(item as ItemFn);
    match process_component(item) {
        Ok(ok) => ok.into(),
        Err(e) => e
            .into_compile_error()
            .into(),
    }
}

fn process_component(item: ItemFn) -> syn::Result<TokenStream> {
    let ItemFn {
        attrs,
        vis,
        sig,
        block,
    } = item;
    let Signature {
        asyncness,
        ident,
        inputs,
        generics,
        output,
        ..
    } = sig;
    let destructure = inputs
        .iter()
        .map(|arg| match arg {
            FnArg::Typed(pat) => Ok(&pat.pat),
            FnArg::Receiver(..) => Err(syn::Error::new(
                arg.span(),
                "unexpected self argument",
            )),
        })
        .collect::<syn::Result<Vec<_>>>()?;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    Ok(quote! {
        #[derive(typed_builder::TypedBuilder)]
        #vis struct #ident #impl_generics #where_clause {
            #inputs
        }

        impl #impl_generics #ident #ty_generics #where_clause {
            #(#attrs)*
            #asyncness fn html(&self) #output {
                let #ident { #(#destructure)* } = self;
                #block
            }
        }
    })
}

#[proc_macro]
pub fn mdx_include(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as LitStr);
    match process_mdx_include(&input.value()) {
        Ok(ok) => ok.into(),
        Err(e) => e
            .into_compile_error()
            .into(),
    }
}

fn process_mdx_include(path: &str) -> syn::Result<TokenStream> {
    let path = Path::new(path);
    if !path.exists() {
        return Err(syn::Error::new(
            Span::call_site(),
            "File does not exist",
        ));
    }
    match path.is_dir() {
        true => {
            let items = visit_dir(path, path)?
                .map(|(path_part, html)| quote!((#path_part, { let path = #path_part; #html })));
            Ok(quote!([#(#items),*] as [(&'static str, String); _]))
        },
        false => visit_file(path, path).map(|(_, x)| x),
    }
}

fn visit_dir(root: &Path, dir: &Path) -> syn::Result<impl Iterator<Item = (String, TokenStream)>> {
    let mut result = vec![];
    for entry in std::fs::read_dir(dir).map_err(|e| syn::Error::new(Span::call_site(), e))? {
        let entry = entry.map_err(|e| syn::Error::new(Span::call_site(), e))?;
        let path = entry.path();
        match path.is_dir() {
            true => result.extend(visit_dir(root, &path)?),
            false
                if path
                    .extension()
                    .map(|x| x.to_string_lossy())
                    == Some(std::borrow::Cow::Borrowed(
                        "mdx",
                    )) =>
                result.push(visit_file(root, &path)?),
            _ => (),
        }
    }
    Ok(result.into_iter())
}

fn visit_file(root: &Path, file: &Path) -> syn::Result<(String, TokenStream)> {
    let path_part = file
        .strip_prefix(root)
        .map(|p| p.to_string_lossy())
        .unwrap_or_else(|_| file.to_string_lossy())
        .into_owned();
    let html = process_mdx(
        &std::fs::read_to_string(file).map_err(|e| syn::Error::new(Span::call_site(), e))?,
    )?;
    Ok((path_part, html))
}

#[proc_macro]
pub fn mdx(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let input = parse_macro_input!(input as LitStr);
    match process_mdx(&input.value()) {
        Ok(ok) => ok.into(),
        Err(e) => e
            .into_compile_error()
            .into(),
    }
}

fn process_mdx(input: &str) -> syn::Result<TokenStream> {
    let exprs = &mut vec![];
    Ok(mdx_to_html(
        &parse_file(
            &mut unindent(input).trim_matches(|c| c == '\n' || c == '\r'),
            exprs,
        )?,
        exprs,
    ))
}

/// remove leading whitespace, also replaces all "\r\n" by "\n"
fn unindent(s: &str) -> String {
    let lines: Vec<&str> = s
        .lines()
        .collect();

    let min_indent = lines
        .iter()
        .filter(|line| {
            !line
                .trim()
                .is_empty()
        }) // ignore blank lines
        .map(|line| {
            line.chars()
                .take_while(|c| c.is_whitespace())
                .count()
        })
        .min()
        .unwrap_or(0);

    lines
        .iter()
        .map(|line| {
            if line.len() >= min_indent {
                &line[min_indent..]
            } else {
                *line // again blank lines
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_file(input: &mut &str, exprs: &mut Vec<Expr>) -> syn::Result<Vec<Mdx>> {
    let mut results = vec![];

    while input.is_some() {
        // <start>\n or \n\n\n should not do anything
        input.shift_starting('\n');

        // <start># or \n\n#
        if let Some(hashes) = input.shift_starting('#') {
            results.push(Mdx::element(
                &format!("h{}", hashes.len()),
                Some(t!(parse_content(
                    input, exprs, None
                ))),
            ));
            continue;
        }

        // <start>` or \n\n`
        if let Some(code) = t!(parse_code(input, true).into_result_option()) {
            results.push(code);
            continue;
        }

        // tag
        if let Some(tag) = t!(parse_tag(input, exprs).into_result_option()) {
            results.push(tag);
            continue;
        }

        // TODO \n\n-, \n\n|, etc

        // something else at that position, must be a paragraph
        results.push(Mdx::element(
            "p",
            Some(t!(parse_content(
                input, exprs, None
            ))),
        ));
    }

    Ok(results)
}

fn parse_content(
    input: &mut &str,
    exprs: &mut Vec<Expr>,
    mut alt_end: Option<&str>,
) -> syn::Result<Vec<Mdx>> {
    let mut results = vec![];
    let mut current_text = String::new();

    fn finish_text(current_text: &mut String, results: &mut Vec<Mdx>) {
        let text = current_text.trim();
        if !text.is_empty() {
            results.push(Mdx::text(current_text))
        }
        current_text.clear();
    }

    loop {
        if input
            .shift_starting("\n\n")
            .is_some()
        {
            break;
        }

        if input
            .shift_starting("\n")
            .is_some()
        {
            continue;
        }

        // TODO handle html entities (its a huge list, which I don't want to do anytime soon...)

        if let Some(escaped) = input.shift_starting(regex(r#"\."#)) {
            current_text.push_str(&escaped[1..]);
            continue;
        }

        if let Some(s) = alt_end
            && input
                .shift_starting(s)
                .is_some()
        {
            alt_end = None;
            break;
        }

        // b
        if let Some(b) = input.shift_starting("**") {
            finish_text(
                &mut current_text,
                &mut results,
            );
            let content = t!(parse_content(
                input,
                exprs,
                Some(b)
            ));
            results.push(Mdx::element(
                "b",
                Some(content),
            ));
            continue;
        }

        // i
        if let Some(i) = input.shift_starting("*") {
            finish_text(
                &mut current_text,
                &mut results,
            );
            let content = t!(parse_content(
                input,
                exprs,
                Some(i)
            ));
            results.push(Mdx::element(
                "i",
                Some(content),
            ));
            continue;
        }

        // b
        if let Some(b) = input.shift_starting("__") {
            finish_text(
                &mut current_text,
                &mut results,
            );
            let content = t!(parse_content(
                input,
                exprs,
                Some(b)
            ));
            results.push(Mdx::element(
                "b",
                Some(content),
            ));
            continue;
        }

        // i
        if let Some(i) = input.shift_starting("_") {
            finish_text(
                &mut current_text,
                &mut results,
            );
            let content = t!(parse_content(
                input,
                exprs,
                Some(i)
            ));
            results.push(Mdx::element(
                "i",
                Some(content),
            ));
            continue;
        }

        // strike
        if let Some(s) = input.shift_starting("~~") {
            finish_text(
                &mut current_text,
                &mut results,
            );
            let content = t!(parse_content(
                input,
                exprs,
                Some(s)
            ));
            results.push(Mdx::element(
                "strike",
                Some(content),
            ));
            continue;
        }

        // code
        if let Some(code) = t!(parse_code(input, false).into_result_option()) {
            finish_text(
                &mut current_text,
                &mut results,
            );
            results.push(code);
            continue;
        }

        // tag
        if let Some(tag) = t!(parse_tag(input, exprs).into_result_option()) {
            finish_text(
                &mut current_text,
                &mut results,
            );
            results.push(tag);
            continue;
        }

        // expr
        if let Some(expr) = t!(parse_expr(input).into_result_option()) {
            finish_text(
                &mut current_text,
                &mut results,
            );
            results.push(MdxValue::expr(exprs, expr).into());
            continue;
        }

        let Some(b) = input.shift(1) else {
            break;
        };
        current_text.push_str(b);
    }
    finish_text(
        &mut current_text,
        &mut results,
    );

    if let Some(alt_end) = alt_end {
        results.insert(0, Mdx::text(alt_end));
    }

    Ok(results)
}

fn parse_expr(input: &mut &str) -> syn::TriState<Expr> {
    input.save(|input| {
        t!(TriState::from_option(
            input.shift_starting("{")
        ));
        // FIXME hack TokenStream::from_str for proper solution of stopping parse at stray `}`
        let mut end_positions = input
            .char_indices()
            .filter(|(_, c)| *c == '}');
        let tokens = loop {
            let Some((end_pos, _)) = end_positions.next() else {
                return Bad(syn::Error::new(
                    Span::call_site(),
                    "unbalanced {}: missing } at the end",
                ));
            };
            match TokenStream::from_str(&input[..end_pos]) {
                Ok(ok) => {
                    input
                        .shift(end_pos)
                        .unwrap();
                    break ok;
                },
                _ => continue,
            }
        };
        let expr = t!(TriState::from_result(
            syn::parse2::<syn::Expr>(tokens)
        ));
        t!(TriState::from_option(
            input.shift_starting("}")
        ));
        Good(expr)
    })
}

fn parse_code(input: &mut &str, initially_block: bool) -> syn::TriState<Mdx> {
    let ticks = t!(TriState::from_option(
        input.shift_starting('`')
    ));
    let block = initially_block || ticks.len() >= 3;
    let name = if block {
        input
            .shift_starting(regex("[A-Za-z0-9,]+\n"))
            .unwrap_or_default()
            .trim()
    } else {
        ""
    };

    let mut result = String::new();
    loop {
        if input
            .shift_starting(ticks)
            .is_some()
        {
            return Good(Mdx::Element {
                tag_name: "code".into(),
                attrs: vec![(
                    "lang".into(),
                    Some(name.into()),
                )],
                children: Some(vec![
                    MdxValue::from(result).into(),
                ]),
            });
        }

        let Some(c) = input.shift(1) else {
            break;
        };
        result.push_str(c)
    }

    Bad(syn::Error::new(
        Span::call_site(),
        format!("expected {ticks}"),
    ))
}

fn parse_tag(input: &mut &str, exprs: &mut Vec<Expr>) -> syn::TriState<Mdx> {
    input.save(|input| {
        t!(TriState::from_option(
            input.shift_starting("<")
        ));
        // TODO path
        let tag_name = t!(TriState::from_option(
            input.shift_starting(regex(
                r"[A-Za-z][A-Za-z0-9\-\:\.]*"
            ))
        ));
        // TODO generics
        _ = input.shift_starting(' ');

        let mut attrs = HashMap::new();
        let mut content = None;

        loop {
            if input
                .shift_starting("/>")
                .is_some()
            {
                break;
            }

            if input
                .shift_starting(">")
                .is_some()
            {
                // TODO handle style and script differently

                content = Some(t!(TriState::from_result(
                    parse_content(
                        input,
                        exprs,
                        Some(&format!("</{tag_name}>"))
                    )
                )));
                break;
            }

            let attr_name = t!(TriState::from_option(
                input.shift_starting(regex(
                    r"[A-Za-z][A-Za-z0-9\-\:\.]*"
                ))
            ));
            _ = input.shift_starting(' ');
            let attr_value = if input
                .shift_starting("=")
                .is_some()
            {
                _ = input.shift_starting(' ');

                // TODO literal or ident

                Some(t!(parse_expr(input)))
            } else {
                None
            };

            if attrs
                .insert(attr_name, attr_value)
                .is_some()
            {
                return t!(Bad(syn::Error::new(
                    attr_name.span(),
                    format!("duplicate attribute {attr_name}")
                )));
            }

            _ = input.shift_starting(' ');
        }

        if tag_name
            .chars()
            .next()
            .is_some_and(|x| x.is_uppercase())
        {
            let tag_name = format_ident!("{tag_name}");
            let props = attrs
                .into_iter()
                .map(|(attr_name, attr_value)| {
                    let attr_name = format_ident!("{attr_name}");
                    quote!(.#attr_name((#attr_value).into()))
                });
            let children = match content {
                None => quote!(),
                Some(content) => {
                    let children = mdx_to_html(&content, exprs);
                    quote!(.children(#children))
                },
            };
            Good(
                MdxValue::expr(
                    exprs,
                    parse_quote! {
                        #tag_name::builder()
                            #(#props)*
                            #children
                            .build()
                            .html()
                    },
                )
                .into(),
            )
        } else {
            let attrs = attrs
                .into_iter()
                .map(|(attr_name, attr_value)| {
                    (
                        attr_name.into(),
                        attr_value.map(|attr_value| MdxValue::expr(exprs, attr_value)),
                    )
                })
                .collect();
            Good(Mdx::Element {
                tag_name: tag_name.into(),
                attrs,
                children: content,
            })
        }
    })
}

enum MdxValue {
    Text(String),
    RustExpr(usize),
}

impl<S: ToString> From<S> for MdxValue {
    fn from(value: S) -> Self { Self::Text(value.to_string()) }
}

impl MdxValue {
    fn expr(exprs: &mut Vec<Expr>, expr: Expr) -> Self {
        exprs.push(parse_quote! {
            async {
                #expr.await
                    .replace("&", "&amp;")
                    .replace("<", "&lt;")
                    .replace(">", "&gt;")
                    .replace("\"", "&quot;")
                    .replace("'", "&#39;")
            }
        });
        Self::RustExpr(exprs.len() - 1)
    }

    fn format_string(&self) -> String {
        match self {
            MdxValue::Text(text) => text.clone(),
            MdxValue::RustExpr(index) => format!("{{{}}}", index),
        }
    }
}

enum Mdx {
    MdxValue(MdxValue),
    Element {
        tag_name: String,
        attrs: Vec<(String, Option<MdxValue>)>,
        children: Option<Vec<Mdx>>,
    },
}

impl From<MdxValue> for Mdx {
    fn from(value: MdxValue) -> Self { Self::MdxValue(value) }
}

impl Mdx {
    fn text(text: &str) -> Self {
        Self::MdxValue(MdxValue::Text(
            text.to_string(),
        ))
    }

    fn element(tag_name: &str, children: Option<Vec<Mdx>>) -> Self {
        Self::Element {
            tag_name: tag_name.into(),
            attrs: vec![],
            children,
        }
    }

    fn format_string(&self) -> String {
        match self {
            Mdx::MdxValue(v) => v.format_string(),
            Mdx::Element {
                tag_name,
                attrs,
                children: Some(children),
            } => {
                format!(
                    "<{tag_name}{}>{}</{tag_name}>",
                    attrs
                        .iter()
                        .map(|(k, v)| match v {
                            Some(v) => format!(
                                r#" {k}="{}""#,
                                v.format_string()
                            ),
                            None => format!(" {k}"),
                        })
                        .collect::<String>(),
                    children
                        .iter()
                        .map(Mdx::format_string)
                        .collect::<String>()
                )
            },
            Mdx::Element {
                tag_name,
                attrs,
                children: None,
            } => {
                format!(
                    "<{tag_name}{} />",
                    attrs
                        .iter()
                        .map(|(k, v)| match v {
                            Some(v) => format!(
                                r#" {k}="{}""#,
                                v.format_string()
                            ),
                            None => format!(" {k}"),
                        })
                        .collect::<String>()
                )
            },
        }
    }
}

fn mdx_to_html(mdx: &[Mdx], exprs: &[Expr]) -> TokenStream {
    let format = mdx
        .iter()
        .map(Mdx::format_string)
        .collect::<String>();
    let used_exprs = mdx
        .iter()
        .filter_map(|mdx| match *mdx {
            Mdx::MdxValue(MdxValue::RustExpr(expr)) => Some(expr),
            _ => None,
        })
        .collect::<Vec<_>>();
    if used_exprs.is_empty() {
        return quote!(::std::format!(#format));
    }
    let items = (0..used_exprs.len())
        .map::<syn::Index, _>(|i| i.into())
        .map::<ExprField, _>(|i| parse_quote!(awaited.#i));
    let exprs = used_exprs
        .into_iter()
        .map(|expr| &exprs[expr]);
    quote! {
        {
            let awaited = ::futures::join!(#(#exprs),*);
            ::std::format!(#format, #(#items),*)
        }
    }
}
