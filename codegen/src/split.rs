//! Splits `progeny`'s generated Rust files into per-OpenAPI-tag feature-gated
//! modules so consumers compile only the GitHub API domains they enable.

mod models;
mod operations;

use std::collections::{BTreeMap, BTreeSet};

use askama::Template;
use camino::Utf8Path;
use models::{Ns, partition_models};
use operations::{OpIndex, build_op_index, transform_operations};
use quote::ToTokens;
use syn::{
    Attribute, Fields, File, Ident, ImplItem, Item, ItemImpl, Path, PathSegment, Type, parse_quote,
    visit::{Visit, visit_path},
    visit_mut::{self, VisitMut},
};
use thiserror::Error;

use crate::CodegenError;

#[derive(Debug, Error)]
pub(crate) enum SplitError {
    #[error("progeny output missing `{file}`")]
    MissingFile { file: &'static str },
    #[error("parse {file}: {source}")]
    ParseRust {
        file: &'static str,
        source: syn::Error,
    },
    #[error("Operation variant count ({variants}) != TABLE len ({entries})")]
    OperationTableMismatch { variants: usize, entries: usize },
    #[error("cannot determine OpenAPI tag for operation `{variant}` (`{rust_name}`)")]
    UnknownOperationTag { variant: String, rust_name: String },
    #[error("missing tag for {scope}::{variant}")]
    MissingVariantTag { scope: String, variant: String },
    #[error("enum `{name}` not found in operations.rs")]
    MissingEnum { name: &'static str },
    #[error("static `TABLE` array not found in operations.rs")]
    MissingTable,
    #[error("failed to read `rust_name` from operations::TABLE entry")]
    MissingEntryRustName,
    #[error("unrecognized impl target in client.rs")]
    UnrecognizedImplTarget,
    #[error("unrecognized top-level item in client.rs")]
    UnrecognizedClientDeclaration,
    #[error("unrecognized top-level item in types.rs")]
    UnrecognizedTypesDeclaration,
    #[error("unrecognized item in types::read")]
    UnrecognizedReadTypesDeclaration,
    #[error("out_dir has no parent")]
    MissingOutDirParent,
    #[error("cannot map client item `{name}` to an OpenAPI tag")]
    UnknownClientItemTag { name: String },
}

#[derive(Template)]
#[template(path = "generated_mod.rs.j2", escape = "none")]
struct GeneratedModTemplate<'a> {
    spec_path: &'a str,
    api_version: &'a str,
}

#[derive(Template)]
#[template(path = "client_mod.rs.j2", escape = "none")]
struct ClientModTemplate<'a> {
    core_body: &'a str,
    tags: &'a [String],
}

#[derive(Template)]
#[template(path = "types_mod.rs.j2", escape = "none")]
struct TypesModTemplate<'a> {
    has_shared: bool,
    tags: &'a [String],
}

#[derive(Template)]
#[template(path = "read_mod.rs.j2", escape = "none")]
struct ReadModTemplate<'a> {
    has_shared: bool,
    tags: &'a [String],
}

/// Splits `progeny`'s emitted source files into feature-gated per-tag files.
pub(crate) fn split_github_output(
    progeny_files: &BTreeMap<camino::Utf8PathBuf, String>,
    op_tags: &BTreeMap<String, String>,
    configured_tags: &[String],
    spec_path: &str,
    api_version: &str,
) -> Result<BTreeMap<String, String>, CodegenError> {
    let operations_src = get_file(progeny_files, "src/operations.rs")?;
    let client_src = get_file(progeny_files, "src/client.rs")?;
    let types_src = get_file(progeny_files, "src/types.rs")?;
    let support_src = get_file(progeny_files, "src/support.rs")?;

    let mut operations_file = parse_rust("operations.rs", operations_src)?;
    let mut client_file = parse_rust("client.rs", client_src)?;
    let mut types_file = parse_rust("types.rs", types_src)?;
    let mut support_file = parse_rust("support.rs", support_src)?;

    for file in [
        &mut operations_file,
        &mut client_file,
        &mut types_file,
        &mut support_file,
    ] {
        strip_allow_attrs(file);
    }
    strip_client_feature_cfgs(&mut support_file);

    let op_index = build_op_index(&operations_file, op_tags, configured_tags)?;
    transform_operations(&mut operations_file, &op_index)?;

    let (core_client, tag_clients, client_type_seeds) =
        split_client(client_file, &op_index, configured_tags)?;

    let models::PartitionedModels {
        strict_shared,
        strict_tags: strict_by_tag,
        read_shared,
        read_tags: read_by_tag,
    } = partition_models(types_file, &client_type_seeds, configured_tags)?;

    let mut out = BTreeMap::new();

    let generated_mod = GeneratedModTemplate {
        spec_path,
        api_version,
    }
    .render()
    .map_err(|err| CodegenError::Template(err.to_string()))?;
    out.insert("generated.rs".to_owned(), generated_mod);

    out.insert(
        "generated/operations.rs".to_owned(),
        format_generated(&operations_file),
    );
    out.insert(
        "generated/support.rs".to_owned(),
        format_generated(&support_file),
    );

    let core_client_body = prettyplease::unparse(&core_client);
    let active_client_tags: Vec<String> = configured_tags
        .iter()
        .filter(|tag| tag_clients.contains_key(tag.as_str()))
        .cloned()
        .collect();
    let client_mod = ClientModTemplate {
        core_body: core_client_body.trim(),
        tags: &active_client_tags,
    }
    .render()
    .map_err(|err| CodegenError::Template(err.to_string()))?;
    out.insert("generated/client.rs".to_owned(), client_mod);

    for (tag, file) in tag_clients {
        out.insert(
            format!("generated/client/{tag}.rs"),
            format_generated(&file),
        );
    }

    let active_strict_tags: Vec<String> = configured_tags
        .iter()
        .filter(|tag| strict_by_tag.contains_key(tag.as_str()))
        .cloned()
        .collect();
    let types_mod = TypesModTemplate {
        has_shared: !strict_shared.items.is_empty(),
        tags: &active_strict_tags,
    }
    .render()
    .map_err(|err| CodegenError::Template(err.to_string()))?;
    out.insert("generated/types.rs".to_owned(), types_mod);

    if !strict_shared.items.is_empty() {
        out.insert(
            "generated/types/shared.rs".to_owned(),
            format_generated(&strict_shared),
        );
    }
    for (tag, file) in strict_by_tag {
        out.insert(format!("generated/types/{tag}.rs"), format_generated(&file));
    }

    let active_read_tags: Vec<String> = configured_tags
        .iter()
        .filter(|tag| read_by_tag.contains_key(tag.as_str()))
        .cloned()
        .collect();
    let read_mod = ReadModTemplate {
        has_shared: !read_shared.items.is_empty(),
        tags: &active_read_tags,
    }
    .render()
    .map_err(|err| CodegenError::Template(err.to_string()))?;
    out.insert("generated/types/read.rs".to_owned(), read_mod);

    if !read_shared.items.is_empty() {
        out.insert(
            "generated/types/read/shared.rs".to_owned(),
            format_generated(&read_shared),
        );
    }
    for (tag, file) in read_by_tag {
        out.insert(
            format!("generated/types/read/{tag}.rs"),
            format_generated(&file),
        );
    }

    Ok(out)
}

fn get_file<'a>(
    files: &'a BTreeMap<camino::Utf8PathBuf, String>,
    key: &'static str,
) -> Result<&'a str, CodegenError> {
    files
        .get(Utf8Path::new(key))
        .map(String::as_str)
        .ok_or(CodegenError::Split(SplitError::MissingFile { file: key }))
}

fn parse_rust(name: &'static str, src: &str) -> Result<File, CodegenError> {
    syn::parse_file(src)
        .map_err(|source| CodegenError::Split(SplitError::ParseRust { file: name, source }))
}

fn format_generated(file: &File) -> String {
    let body = prettyplease::unparse(file);
    let mut out = String::from("// @generated by ctl-forge-codegen -- do not edit.");
    out.push('\n');
    out.push_str(&format!("{}{body}", '\n'));
    out
}

fn cfg_tag(tag: &str) -> Attribute {
    let feature = format!("github-{tag}");
    parse_quote!(#[cfg(feature = #feature)])
}

fn cfg_tags(tags: &BTreeSet<String>) -> Attribute {
    if tags.len() == 1 {
        let tag = tags.iter().next().expect("len == 1");
        return cfg_tag(tag);
    }
    let features: Vec<String> = tags.iter().map(|t| format!("github-{t}")).collect();
    parse_quote!(#[cfg(any(#(feature = #features),*))])
}

fn strip_allow_attrs(file: &mut File) {
    struct AllowStripper;
    impl VisitMut for AllowStripper {
        fn visit_attributes_mut(&mut self, attrs: &mut Vec<Attribute>) {
            attrs.retain(|attr| !attr.path().is_ident("allow"));
            for attr in attrs {
                visit_mut::visit_attribute_mut(self, attr);
            }
        }
    }
    file.attrs.retain(|attr| !attr.path().is_ident("allow"));
    AllowStripper.visit_file_mut(file);
}

fn strip_client_feature_cfgs(file: &mut File) {
    struct CfgStripper;
    impl VisitMut for CfgStripper {
        fn visit_attributes_mut(&mut self, attrs: &mut Vec<Attribute>) {
            attrs.retain(|attr| {
                if !attr.path().is_ident("cfg") {
                    return true;
                }
                let rendered = ToTokens::to_token_stream(attr).to_string();
                !rendered.contains(r#""client""#)
            });
            for attr in attrs {
                visit_mut::visit_attribute_mut(self, attr);
            }
        }
    }
    CfgStripper.visit_file_mut(file);
}

type SplitClientResult = (
    File,
    BTreeMap<String, File>,
    BTreeMap<String, BTreeSet<(Ns, String)>>,
);

fn split_client(
    client_file: File,
    op_index: &OpIndex,
    configured_tags: &[String],
) -> Result<SplitClientResult, CodegenError> {
    let mut core_items: Vec<Item> = Vec::new();
    let mut tag_methods: BTreeMap<String, Vec<ImplItem>> = BTreeMap::new();
    let mut tag_items: BTreeMap<String, Vec<Item>> = BTreeMap::new();

    for item in client_file.items {
        match item {
            Item::Use(_) => core_items.push(item),
            Item::Struct(mut item_struct) if item_struct.ident == "Client" => {
                if let Fields::Named(ref mut fields) = item_struct.fields {
                    for field in &mut fields.named {
                        field.vis = parse_quote!(pub(super));
                    }
                }
                core_items.push(Item::Struct(item_struct));
            }
            Item::Struct(ref s) if s.ident == "Degraded" => {
                core_items.push(item);
            }
            Item::Struct(mut item_struct) if item_struct.ident == "Observer" => {
                item_struct.vis = parse_quote!(pub(super));
                core_items.push(Item::Struct(item_struct));
            }
            Item::Fn(ref f) if f.sig.ident == "http_method" => {
                core_items.push(item);
            }
            Item::Impl(mut item_impl) => {
                let target = impl_target_name(&item_impl);
                match target.as_deref() {
                    Some("Observer") => core_items.push(Item::Impl(item_impl)),
                    Some("Client") if item_impl.trait_.is_some() => {
                        core_items.push(Item::Impl(item_impl));
                    }
                    Some("Client") => {
                        let mut core_client_methods = Vec::new();
                        for impl_item in item_impl.items {
                            if let ImplItem::Fn(mut method) = impl_item {
                                let name = method.sig.ident.to_string();
                                if let Some(tag) = op_index.rust_name_to_tag.get(&name) {
                                    tag_methods
                                        .entry(tag.clone())
                                        .or_default()
                                        .push(ImplItem::Fn(method));
                                } else {
                                    if name == "observed" {
                                        method.vis = parse_quote!(pub(super));
                                    }
                                    core_client_methods.push(ImplItem::Fn(method));
                                }
                            } else {
                                core_client_methods.push(impl_item);
                            }
                        }
                        item_impl.items = core_client_methods;
                        core_items.push(Item::Impl(item_impl));
                    }
                    Some(name) => {
                        let tag = match_client_item_tag(name, op_index)?;
                        tag_items
                            .entry(tag.to_owned())
                            .or_default()
                            .push(Item::Impl(item_impl));
                    }
                    None => {
                        return Err(CodegenError::Split(SplitError::UnrecognizedImplTarget));
                    }
                }
            }
            other => {
                let name = item_primary_name(&other).ok_or(CodegenError::Split(
                    SplitError::UnrecognizedClientDeclaration,
                ))?;
                let tag = match_client_item_tag(&name, op_index)?;
                tag_items.entry(tag.to_owned()).or_default().push(other);
            }
        }
    }

    let mut seeds: BTreeMap<String, BTreeSet<(Ns, String)>> = BTreeMap::new();
    let mut tag_files: BTreeMap<String, File> = BTreeMap::new();

    for tag in configured_tags {
        let methods = tag_methods.remove(tag).unwrap_or_default();
        let mut items = tag_items.remove(tag).unwrap_or_default();
        if methods.is_empty() && items.is_empty() {
            continue;
        }

        let mut collector = ClientTypeSeedCollector::default();
        for m in &methods {
            collector.visit_impl_item(m);
        }
        for it in &items {
            collector.visit_item(it);
        }
        seeds.insert(tag.clone(), collector.seeds);

        let mut file_items: Vec<Item> = vec![
            parse_quote!(
                use super::super::{operations, support};
            ),
            parse_quote!(
                use super::{Client, Degradations, Error, ResponseValue, http_method};
            ),
        ];

        if !methods.is_empty() {
            let mut client_impl: ItemImpl = parse_quote!(impl Client {});
            client_impl.items = methods;
            file_items.push(Item::Impl(client_impl));
        }
        file_items.append(&mut items);

        let mut tag_file = File {
            shebang: None,
            frontmatter: None,
            attrs: Vec::new(),
            items: file_items,
        };
        rewrite_client_submodule_paths(&mut tag_file);
        tag_files.insert(tag.clone(), tag_file);
    }

    let core_file = File {
        shebang: None,
        frontmatter: None,
        attrs: Vec::new(),
        items: core_items,
    };

    Ok((core_file, tag_files, seeds))
}

fn match_client_item_tag<'a>(name: &str, op_index: &'a OpIndex) -> Result<&'a str, CodegenError> {
    op_index
        .variant_prefixes
        .iter()
        .find(|(prefix, _)| name.starts_with(prefix.as_str()))
        .map(|(_, tag)| tag.as_str())
        .ok_or_else(|| {
            CodegenError::Split(SplitError::UnknownClientItemTag {
                name: name.to_owned(),
            })
        })
}

#[derive(Default)]
struct ClientTypeSeedCollector {
    seeds: BTreeSet<(Ns, String)>,
}

impl<'ast> Visit<'ast> for ClientTypeSeedCollector {
    fn visit_path(&mut self, path: &'ast Path) {
        let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        if segs.len() >= 3 && segs[0] == "super" && segs[1] == "types" {
            if segs.len() >= 4 && segs[2] == "read" {
                self.seeds.insert((Ns::Read, segs[3].clone()));
            } else if segs[2] != "read" {
                self.seeds.insert((Ns::Strict, segs[2].clone()));
            }
        }
        visit_path(self, path);
    }
}

fn rewrite_client_submodule_paths(file: &mut File) {
    struct Rewriter;
    impl Rewriter {
        fn maybe_prepend_super(path: &mut Path) -> bool {
            if path.leading_colon.is_none() && path.segments.len() >= 2 {
                let first = &path.segments[0].ident;
                let second = &path.segments[1].ident;
                if first == "super"
                    && (second == "types" || second == "support" || second == "operations")
                {
                    let extra: PathSegment = parse_quote!(super);
                    path.segments.insert(0, extra);
                    return true;
                }
            }
            false
        }
    }
    impl VisitMut for Rewriter {
        fn visit_expr_path_mut(&mut self, expr_path: &mut syn::ExprPath) {
            if let Some(qself) = &mut expr_path.qself {
                self.visit_type_mut(&mut qself.ty);
                if Self::maybe_prepend_super(&mut expr_path.path) && qself.position > 0 {
                    qself.position += 1;
                }
                for seg in &mut expr_path.path.segments {
                    self.visit_path_arguments_mut(&mut seg.arguments);
                }
                return;
            }
            visit_mut::visit_expr_path_mut(self, expr_path);
        }

        fn visit_type_path_mut(&mut self, type_path: &mut syn::TypePath) {
            if let Some(qself) = &mut type_path.qself {
                self.visit_type_mut(&mut qself.ty);
                if Self::maybe_prepend_super(&mut type_path.path) && qself.position > 0 {
                    qself.position += 1;
                }
                for seg in &mut type_path.path.segments {
                    self.visit_path_arguments_mut(&mut seg.arguments);
                }
                return;
            }
            visit_mut::visit_type_path_mut(self, type_path);
        }

        fn visit_path_mut(&mut self, path: &mut Path) {
            let _ = Self::maybe_prepend_super(path);
            visit_mut::visit_path_mut(self, path);
        }
    }
    Rewriter.visit_file_mut(file);
}

fn item_primary_name(item: &Item) -> Option<String> {
    match item {
        Item::Struct(s) => Some(s.ident.to_string()),
        Item::Enum(e) => Some(e.ident.to_string()),
        Item::Type(t) => Some(t.ident.to_string()),
        Item::Fn(f) => Some(f.sig.ident.to_string()),
        Item::Const(c) => Some(c.ident.to_string()),
        Item::Static(s) => Some(s.ident.to_string()),
        Item::Trait(t) => Some(t.ident.to_string()),
        Item::Impl(i) => impl_target_name(i),
        _ => None,
    }
}

fn impl_target_name(item_impl: &ItemImpl) -> Option<String> {
    type_last_ident(&item_impl.self_ty).map(ToString::to_string)
}

fn type_last_ident(ty: &Type) -> Option<&Ident> {
    match ty {
        Type::Path(tp) => tp.path.segments.last().map(|s| &s.ident),
        Type::Reference(tr) => type_last_ident(&tr.elem),
        Type::Group(tg) => type_last_ident(&tg.elem),
        _ => None,
    }
}
