//! Parser and code generator for structured `table` and `fields` blocks inside
//! `doc!`, `skill!`, and `topic!`.

use proc_macro2::{Delimiter, Ident, Span, TokenStream};
use quote::quote;

use crate::cursor::{Cursor, Diagnostics};
use crate::parse_inline::{InlineStop, parse_control, parse_inline_stmts, role_variant_tokens};

/// Parse `table { head { ... } row { ... } }` or `table(role) { ... }`.
pub(crate) fn parse_table(
    span: Span,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let uniform_role = cursor.eat_group(Delimiter::Parenthesis).and_then(|parens| {
        let mut role_cursor = Cursor::new(parens.stream());
        if let Some(role_ident) = role_cursor.eat_ident() {
            let resolved = role_variant_tokens(&role_ident.to_string());
            if resolved.is_none() {
                diag.error(
                    role_ident.span(),
                    format!("unknown table role `{role_ident}`"),
                );
            }
            resolved
        } else {
            diag.error(parens.span(), "expected role name inside `table(...)`");
            None
        }
    });

    let Some(group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(span, "expected `table { head { ... } row { ... } }`");
        return;
    };
    let mut table_cursor = Cursor::new(group.stream());
    let Some(head_kw) = table_cursor.eat_ident() else {
        diag.error(group.span(), "expected `head { ... }` inside `table`");
        return;
    };
    if head_kw != "head" {
        diag.error(
            head_kw.span(),
            format!("expected `head {{ ... }}`, found `{head_kw}`"),
        );
        return;
    }
    let Some(head_group) = table_cursor.eat_group(Delimiter::Brace) else {
        diag.error(head_kw.span(), "expected `head { ... }`");
        return;
    };
    let cols = parse_table_cols(head_group.stream(), diag);
    let col_count = cols.len();
    let table_ident = Ident::new("__ctl_table", Span::mixed_site());
    let rows_stmts = parse_table_rows(&mut table_cursor, &table_ident, col_count, diag);

    let role_chain = uniform_role.map(|r| quote!(.cell_role(#r)));
    stmts.extend(quote! {
        #doc_ident = #doc_ident.table({
            let mut #table_ident = ::ctl_core::document::Table::new([#(#cols),*])#role_chain;
            #rows_stmts
            #table_ident
        });
    });
}

fn parse_table_cols(stream: TokenStream, diag: &mut Diagnostics) -> Vec<TokenStream> {
    let mut cols = Vec::new();
    for item in Cursor::split_comma_exprs(stream) {
        let mut c = Cursor::new(item.clone());
        if let Some(ident) = c.eat_ident()
            && let Some(parens) = c.eat_group(Delimiter::Parenthesis)
            && c.is_empty()
        {
            let hdr = parens.stream();
            let s = ident.span();
            let col = match ident.to_string().as_str() {
                "code" => quote!(::ctl_core::document::Column::code(#hdr)),
                "id" => quote!(::ctl_core::document::Column::id(#hdr)),
                "numeric" => quote!(::ctl_core::document::Column::numeric(#hdr)),
                "ellipsis" => {
                    quote!(::ctl_core::document::Column::text(#hdr).ellipsis())
                }
                other => {
                    diag.error(
                        s,
                        format!(
                            "unknown column kind `{other}`; expected `code`, `id`, `numeric`, or `ellipsis`"
                        ),
                    );
                    quote!(::ctl_core::document::Column::text(#hdr))
                }
            };
            cols.push(col);
            continue;
        }
        cols.push(quote!(::ctl_core::document::Column::from(#item)));
    }
    cols
}

fn parse_table_rows(
    cursor: &mut Cursor,
    table_ident: &Ident,
    expected_cols: usize,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut stmts = TokenStream::new();
    while !cursor.is_empty() {
        if cursor.peek_punct('@') {
            parse_control(cursor, diag, &mut stmts, |inner, inner_diag| {
                parse_table_rows(inner, table_ident, expected_cols, inner_diag)
            });
            continue;
        }
        if let Some(ident) = cursor.eat_ident() {
            if ident == "row" {
                let Some(group) = cursor.eat_group(Delimiter::Brace) else {
                    diag.error(ident.span(), "expected `row { ... }`");
                    continue;
                };
                let raw_cells = Cursor::split_comma_exprs(group.stream());
                if raw_cells.len() != expected_cols {
                    diag.error(
                        group.span(),
                        format!(
                            "table row has {} cell(s), but `head` declared {expected_cols} column(s)",
                            raw_cells.len()
                        ),
                    );
                    continue;
                }
                let cells: Vec<TokenStream> = raw_cells
                    .iter()
                    .map(|cell| parse_table_cell(cell, diag))
                    .collect();
                stmts.extend(quote! {
                    #table_ident = #table_ident.row([#(#cells),*]);
                });
            } else {
                diag.error(
                    ident.span(),
                    format!("expected `row`, `@if`, or `@for`, found `{ident}`"),
                );
            }
            continue;
        }
        if let Some(tt) = cursor.next() {
            diag.error(tt.span(), format!("unexpected token `{tt}` in table"));
        }
    }
    stmts
}

fn parse_table_cell(cell: &TokenStream, diag: &mut Diagnostics) -> TokenStream {
    let mut c = Cursor::new(cell.clone());
    if let Some(braces) = c.eat_group(Delimiter::Brace)
        && c.is_empty()
    {
        let mut inner = Cursor::new(braces.stream());
        let text_ident = Ident::new("__ctl_cell", Span::mixed_site());
        let body = parse_inline_stmts(&mut inner, &text_ident, InlineStop::EndOfStream, diag);
        return quote! {{
            let mut #text_ident = ::ctl_core::document::Text::new();
            #body
            #text_ident
        }};
    }
    quote!(::ctl_core::document::Text::from(#cell))
}

/// Parse `fields { "key" => "value", }` blocks with optional `@if` / `@for`.
pub(crate) fn parse_fields(
    span: Span,
    cursor: &mut Cursor,
    doc_ident: &Ident,
    diag: &mut Diagnostics,
    stmts: &mut TokenStream,
) {
    let Some(group) = cursor.eat_group(Delimiter::Brace) else {
        diag.error(span, r#"expected `fields { "key" => "value", }`"#);
        return;
    };
    let fields_ident = Ident::new("__ctl_fields", Span::mixed_site());
    let mut c = Cursor::new(group.stream());
    let body = parse_fields_entries(&mut c, &fields_ident, diag);
    stmts.extend(quote! {
        #doc_ident = #doc_ident.fields({
            let mut #fields_ident = ::ctl_core::document::Fields::new();
            #body
            #fields_ident
        });
    });
}

fn parse_fields_entries(
    cursor: &mut Cursor,
    fields_ident: &Ident,
    diag: &mut Diagnostics,
) -> TokenStream {
    let mut stmts = TokenStream::new();
    while !cursor.is_empty() {
        if cursor.eat_punct(',').is_some() {
            continue;
        }
        if cursor.peek_punct('@') {
            parse_control(cursor, diag, &mut stmts, |inner, inner_diag| {
                parse_fields_entries(inner, fields_ident, inner_diag)
            });
            continue;
        }
        let Some(key_expr) = cursor.collect_until_fat_arrow() else {
            diag.error(
                cursor.current_span(),
                "expected `key => value` inside `fields`",
            );
            let _ = cursor.rest();
            break;
        };
        let val_tokens = if let Some(braces) = cursor.eat_group(Delimiter::Brace) {
            let _ = cursor.eat_punct(',');
            let mut inner = Cursor::new(braces.stream());
            let text_ident = Ident::new("__ctl_field_val", Span::mixed_site());
            let body = parse_inline_stmts(&mut inner, &text_ident, InlineStop::EndOfStream, diag);
            quote! {{
                let mut #text_ident = ::ctl_core::document::Text::new();
                #body
                #text_ident
            }}
        } else {
            cursor.collect_until_sep()
        };
        stmts.extend(quote! {
            #fields_ident = #fields_ident.row(#key_expr, #val_tokens);
        });
    }
    stmts
}
