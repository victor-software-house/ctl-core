//! Feature-gating transforms for `progeny`'s `operations.rs`.

use std::collections::BTreeMap;

use quote::format_ident;
use syn::{
    Arm, Expr, ExprArray, ExprIndex, ExprMatch, File, ImplItem, Item, ItemEnum, ItemImpl, Lit,
    Member, Pat, parse_quote,
    visit_mut::{self, VisitMut},
};

use super::{SplitError, cfg_tag, impl_target_name};
use crate::CodegenError;

/// Metadata extracted from `operations.rs` mapping each generated operation to
/// its OpenAPI tag.
pub(super) struct OpIndex {
    pub(super) variant_to_tag: BTreeMap<String, String>,
    pub(super) rust_name_to_tag: BTreeMap<String, String>,
    pub(super) variant_prefixes: Vec<(String, String)>,
}

pub(super) fn build_op_index(
    operations_file: &File,
    op_tags: &BTreeMap<String, String>,
    configured_tags: &[String],
) -> Result<OpIndex, CodegenError> {
    let mut normalized_op_tags: BTreeMap<String, String> = BTreeMap::new();
    for (op_id, tag) in op_tags {
        let snake = op_id.replace(['/', '-', '.'], "_").to_ascii_lowercase();
        normalized_op_tags.insert(snake, tag.clone());
    }

    let variants = extract_enum_variants(operations_file, "Operation")?;
    let table_entries = extract_table_entries(operations_file)?;
    if variants.len() != table_entries.len() {
        return Err(CodegenError::Split(SplitError::OperationTableMismatch {
            variants: variants.len(),
            entries: table_entries.len(),
        }));
    }

    let mut variant_to_tag = BTreeMap::new();
    let mut rust_name_to_tag = BTreeMap::new();

    for (variant, entry_expr) in variants.iter().zip(&table_entries) {
        let rust_name = extract_entry_rust_name(entry_expr)?;
        let tag = normalized_op_tags
            .get(&rust_name)
            .cloned()
            .or_else(|| {
                configured_tags
                    .iter()
                    .find(|t| rust_name.starts_with(&format!("{t}_")))
                    .cloned()
            })
            .ok_or_else(|| {
                CodegenError::Split(SplitError::UnknownOperationTag {
                    variant: variant.clone(),
                    rust_name: rust_name.clone(),
                })
            })?;
        variant_to_tag.insert(variant.clone(), tag.clone());
        rust_name_to_tag.insert(rust_name, tag);
    }

    let mut variant_prefixes: Vec<(String, String)> = variant_to_tag
        .iter()
        .map(|(v, t)| (v.clone(), t.clone()))
        .collect();
    variant_prefixes.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));

    Ok(OpIndex {
        variant_to_tag,
        rust_name_to_tag,
        variant_prefixes,
    })
}

pub(super) fn transform_operations(
    file: &mut File,
    op_index: &OpIndex,
) -> Result<(), CodegenError> {
    let variants = extract_enum_variants(file, "Operation")?;
    let route_variants = extract_enum_variants(file, "Route")?;
    let table_entries = extract_table_entries(file)?;

    let mut entry_arms = Vec::with_capacity(variants.len());
    for (variant, entry_expr) in variants.iter().zip(&table_entries) {
        let tag = op_index.variant_to_tag.get(variant).ok_or_else(|| {
            CodegenError::Split(SplitError::MissingVariantTag {
                scope: "Operation".to_owned(),
                variant: variant.clone(),
            })
        })?;
        let attr = cfg_tag(tag);
        let ident = format_ident!("{variant}");
        let arm: Arm = parse_quote!(#attr Self::#ident => #entry_expr);
        entry_arms.push(arm);
    }

    let mut route_op_arms = Vec::with_capacity(route_variants.len());
    for variant in &route_variants {
        let tag = op_index.variant_to_tag.get(variant).ok_or_else(|| {
            CodegenError::Split(SplitError::MissingVariantTag {
                scope: "Route".to_owned(),
                variant: variant.clone(),
            })
        })?;
        let attr = cfg_tag(tag);
        let ident = format_ident!("{variant}");
        let arm: Arm = parse_quote!(#attr Self::#ident => Operation::#ident);
        route_op_arms.push(arm);
    }

    file.items.retain(|item| {
        !matches!(
            item,
            Item::Static(item_static)
                if item_static.ident == "TABLE" || item_static.ident == "ROUTES"
        )
    });

    for item in &mut file.items {
        match item {
            Item::Enum(item_enum)
                if item_enum.ident == "Operation" || item_enum.ident == "Route" =>
            {
                gate_enum_variants(item_enum, &op_index.variant_to_tag)?;
            }
            Item::Impl(item_impl) => {
                let target = impl_target_name(item_impl);
                if target.as_deref() == Some("Operation") {
                    transform_operation_impl(item_impl, &op_index.variant_to_tag, &entry_arms)?;
                } else if target.as_deref() == Some("Route") {
                    transform_route_impl(item_impl, &op_index.variant_to_tag, &route_op_arms)?;
                }
            }
            _ => {}
        }
    }

    Ok(())
}

fn extract_enum_variants(
    file: &File,
    enum_name: &'static str,
) -> Result<Vec<String>, CodegenError> {
    for item in &file.items {
        if let Item::Enum(item_enum) = item
            && item_enum.ident == enum_name
        {
            return Ok(item_enum
                .variants
                .iter()
                .map(|v| v.ident.to_string())
                .collect());
        }
    }
    Err(CodegenError::Split(SplitError::MissingEnum {
        name: enum_name,
    }))
}

fn extract_table_entries(file: &File) -> Result<Vec<Expr>, CodegenError> {
    for item in &file.items {
        if let Item::Static(item_static) = item
            && item_static.ident == "TABLE"
            && let Expr::Array(ExprArray { elems, .. }) = item_static.expr.as_ref()
        {
            return Ok(elems.iter().cloned().collect());
        }
    }
    Err(CodegenError::Split(SplitError::MissingTable))
}

fn extract_entry_rust_name(expr: &Expr) -> Result<String, CodegenError> {
    if let Expr::Struct(expr_struct) = expr {
        for field in &expr_struct.fields {
            if let Member::Named(ident) = &field.member
                && ident == "rust_name"
                && let Expr::Lit(lit) = &field.expr
                && let Lit::Str(lit_str) = &lit.lit
            {
                return Ok(lit_str.value());
            }
        }
    }
    Err(CodegenError::Split(SplitError::MissingEntryRustName))
}

fn gate_enum_variants(
    item_enum: &mut ItemEnum,
    variant_to_tag: &BTreeMap<String, String>,
) -> Result<(), CodegenError> {
    for variant in &mut item_enum.variants {
        let name = variant.ident.to_string();
        let tag = variant_to_tag.get(&name).ok_or_else(|| {
            CodegenError::Split(SplitError::MissingVariantTag {
                scope: item_enum.ident.to_string(),
                variant: name,
            })
        })?;
        variant.attrs.push(cfg_tag(tag));
    }
    Ok(())
}

fn transform_operation_impl(
    item_impl: &mut ItemImpl,
    variant_to_tag: &BTreeMap<String, String>,
    entry_arms: &[Arm],
) -> Result<(), CodegenError> {
    let mut needs_entry_fn = false;

    for impl_item in &mut item_impl.items {
        match impl_item {
            ImplItem::Const(item_const) if item_const.ident == "ALL" => {
                gate_all_slice(&mut item_const.expr, variant_to_tag)?;
            }
            ImplItem::Fn(item_fn) => {
                struct TableReplacer {
                    replaced: bool,
                }
                impl VisitMut for TableReplacer {
                    fn visit_expr_mut(&mut self, expr: &mut Expr) {
                        if let Expr::Index(ExprIndex { expr: base, .. }) = expr
                            && let Expr::Path(path) = base.as_ref()
                            && path.path.is_ident("TABLE")
                        {
                            *expr = parse_quote!(self.entry());
                            self.replaced = true;
                            return;
                        }
                        visit_mut::visit_expr_mut(self, expr);
                    }
                }
                let mut replacer = TableReplacer { replaced: false };
                replacer.visit_impl_item_fn_mut(item_fn);
                if replacer.replaced {
                    needs_entry_fn = true;
                }
            }
            _ => {}
        }
    }

    if needs_entry_fn {
        let entry_fn: ImplItem = parse_quote! {
            const fn entry(self) -> Entry {
                match self {
                    #(#entry_arms),*
                }
            }
        };
        item_impl.items.push(entry_fn);
    }

    Ok(())
}

fn transform_route_impl(
    item_impl: &mut ItemImpl,
    variant_to_tag: &BTreeMap<String, String>,
    route_op_arms: &[Arm],
) -> Result<(), CodegenError> {
    for impl_item in &mut item_impl.items {
        match impl_item {
            ImplItem::Const(item_const) if item_const.ident == "ALL" => {
                gate_all_slice(&mut item_const.expr, variant_to_tag)?;
            }
            ImplItem::Fn(item_fn) => {
                struct RouteRewriter<'a> {
                    variant_to_tag: &'a BTreeMap<String, String>,
                    route_op_arms: &'a [Arm],
                }
                impl VisitMut for RouteRewriter<'_> {
                    fn visit_expr_mut(&mut self, expr: &mut Expr) {
                        if let Expr::Index(ExprIndex { expr: base, .. }) = expr
                            && let Expr::Path(path) = base.as_ref()
                            && path.path.is_ident("ROUTES")
                        {
                            let arms = self.route_op_arms;
                            *expr = parse_quote!(match self { #(#arms),* });
                            return;
                        }
                        visit_mut::visit_expr_mut(self, expr);
                    }

                    fn visit_expr_match_mut(&mut self, m: &mut ExprMatch) {
                        for arm in &mut m.arms {
                            if let Some(variant) = pat_self_variant(&arm.pat)
                                && let Some(tag) = self.variant_to_tag.get(&variant)
                            {
                                arm.attrs.push(cfg_tag(tag));
                            }
                        }
                        visit_mut::visit_expr_match_mut(self, m);
                    }
                }
                RouteRewriter {
                    variant_to_tag,
                    route_op_arms,
                }
                .visit_impl_item_fn_mut(item_fn);
            }
            _ => {}
        }
    }
    Ok(())
}

fn gate_all_slice(
    expr: &mut Expr,
    variant_to_tag: &BTreeMap<String, String>,
) -> Result<(), CodegenError> {
    if let Expr::Reference(expr_ref) = expr
        && let Expr::Array(expr_arr) = expr_ref.expr.as_mut()
    {
        for elem in &mut expr_arr.elems {
            if let Expr::Path(expr_path) = elem
                && let Some(seg) = expr_path.path.segments.last()
            {
                let name = seg.ident.to_string();
                let tag = variant_to_tag.get(&name).ok_or_else(|| {
                    CodegenError::Split(SplitError::MissingVariantTag {
                        scope: "ALL".to_owned(),
                        variant: name,
                    })
                })?;
                expr_path.attrs.push(cfg_tag(tag));
            }
        }
    }
    Ok(())
}

fn pat_self_variant(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Path(pat_path) => {
            let mut segs = pat_path.path.segments.iter();
            let first = segs.next()?;
            let second = segs.next()?;
            if first.ident == "Self" && segs.next().is_none() {
                Some(second.ident.to_string())
            } else {
                None
            }
        }
        _ => None,
    }
}
