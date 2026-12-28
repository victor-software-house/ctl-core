//! Parser and code generator for structured `table` and `fields` blocks inside
//! `doc!`, `skill!`, and `topic!`.

use proc_macro2::{Delimiter, Group, Ident, Span, TokenStream};
use quote::quote;

use crate::{
    cursor::{Cursor, Diagnostics},
    parse_inline::{parse_control, parse_inline_block, role_variant_tokens},
};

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

    let (head_group, mut table_cursor) = match eat_table_head(span, cursor) {
        Ok(head) => head,
        Err((err_span, message)) => {
            diag.error(err_span, message);
            return;
        }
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

fn eat_table_head(span: Span, cursor: &mut Cursor) -> Result<(Group, Cursor), (Span, String)> {
    let group = cursor.eat_group(Delimiter::Brace).ok_or_else(|| {
        (
            span,
            "expected `table { head { ... } row { ... } }`".to_owned(),
        )
    })?;
    let mut table_cursor = Cursor::new(group.stream());
    let head_group = match table_cursor.eat_ident() {
        None => Err((
            group.span(),
            "expected `head { ... }` inside `table`".to_owned(),
        )),
        Some(head_kw) if head_kw != "head" => Err((
            head_kw.span(),
            format!("expected `head {{ ... }}`, found `{head_kw}`"),
        )),
        Some(head_kw) => table_cursor
            .eat_group(Delimiter::Brace)
            .ok_or_else(|| (head_kw.span(), "expected `head { ... }`".to_owned())),
    }?;
    Ok((head_group, table_cursor))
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
        return parse_inline_block(braces.stream(), "__ctl_cell", diag);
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
            parse_inline_block(braces.stream(), "__ctl_field_val", diag)
        } else {
            cursor.collect_until_sep()
        };
        stmts.extend(quote! {
            #fields_ident = #fields_ident.row(#key_expr, #val_tokens);
        });
    }
    stmts
}
