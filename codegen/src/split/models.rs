//! Graph-based partitioning and path rewriting for `progeny`'s `types.rs` and
//! `types::read`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use quote::format_ident;
use syn::token::PathSep;
use syn::visit::{Visit, visit_path};
use syn::visit_mut::{self, VisitMut};
use syn::{Attribute, File, Item, ItemMod, Path, PathSegment, UsePath, UseTree, parse_quote};

use super::{cfg_tags, item_primary_name};
use crate::CodegenError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Ns {
    Strict,
    Read,
}

pub(super) struct PartitionedModels {
    pub strict_shared: File,
    pub strict_tags: BTreeMap<String, File>,
    pub read_shared: File,
    pub read_tags: BTreeMap<String, File>,
}

pub(super) fn partition_models(
    types_file: File,
    client_seeds: &BTreeMap<String, BTreeSet<(Ns, String)>>,
    configured_tags: &[String],
) -> Result<PartitionedModels, CodegenError> {
    let mut strict_groups: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    let mut strict_order: Vec<String> = Vec::new();
    let mut read_items_raw: Vec<Item> = Vec::new();

    for item in types_file.items {
        match item {
            Item::Mod(ItemMod {
                ident,
                content: Some((_, items)),
                ..
            }) if ident == "read" => {
                read_items_raw = items;
            }
            Item::Use(_) => {}
            other => {
                let name = item_primary_name(&other).ok_or_else(|| {
                    CodegenError::Split("unrecognized top-level item in types.rs".to_owned())
                })?;
                if !strict_groups.contains_key(&name) {
                    strict_order.push(name.clone());
                }
                strict_groups.entry(name).or_default().push(other);
            }
        }
    }

    let mut read_groups: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    let mut read_order: Vec<String> = Vec::new();
    for item in read_items_raw {
        if matches!(item, Item::Use(_)) {
            continue;
        }
        let name = item_primary_name(&item)
            .ok_or_else(|| CodegenError::Split("unrecognized item in types::read".to_owned()))?;
        if !read_groups.contains_key(&name) {
            read_order.push(name.clone());
        }
        read_groups.entry(name).or_default().push(item);
    }

    let strict_names: BTreeSet<String> = strict_groups.keys().cloned().collect();
    let read_names: BTreeSet<String> = read_groups.keys().cloned().collect();

    let mut edges: BTreeMap<(Ns, String), BTreeSet<(Ns, String)>> = BTreeMap::new();
    for (name, items) in &strict_groups {
        let deps = collect_type_deps(Ns::Strict, items, &strict_names, &read_names);
        edges.insert((Ns::Strict, name.clone()), deps);
    }
    for (name, items) in &read_groups {
        let deps = collect_type_deps(Ns::Read, items, &strict_names, &read_names);
        edges.insert((Ns::Read, name.clone()), deps);
    }

    let mut item_tags: BTreeMap<(Ns, String), BTreeSet<String>> = BTreeMap::new();
    for (tag, seed_set) in client_seeds {
        let mut visited: BTreeSet<(Ns, String)> = BTreeSet::new();
        let mut queue: VecDeque<(Ns, String)> = VecDeque::new();
        for seed in seed_set {
            if visited.insert(seed.clone()) {
                queue.push_back(seed.clone());
            }
        }
        while let Some(node) = queue.pop_front() {
            item_tags
                .entry(node.clone())
                .or_default()
                .insert(tag.clone());
            if let Some(neighbors) = edges.get(&node) {
                for next in neighbors {
                    if visited.insert(next.clone()) {
                        queue.push_back(next.clone());
                    }
                }
            }
        }
    }

    let all_tag_count = configured_tags.len();
    let strict_only: BTreeSet<String> = strict_names.difference(&read_names).cloned().collect();

    let (strict_shared, strict_by_tag) = partition_namespace(
        Ns::Strict,
        &strict_order,
        strict_groups,
        &item_tags,
        all_tag_count,
        &strict_only,
    );
    let (read_shared, read_by_tag) = partition_namespace(
        Ns::Read,
        &read_order,
        read_groups,
        &item_tags,
        all_tag_count,
        &strict_only,
    );

    Ok(PartitionedModels {
        strict_shared,
        strict_tags: strict_by_tag,
        read_shared,
        read_tags: read_by_tag,
    })
}

fn partition_namespace(
    ns: Ns,
    order: &[String],
    mut groups: BTreeMap<String, Vec<Item>>,
    item_tags: &BTreeMap<(Ns, String), BTreeSet<String>>,
    all_tag_count: usize,
    strict_only: &BTreeSet<String>,
) -> (File, BTreeMap<String, File>) {
    let mut shared_items: Vec<Item> = Vec::new();
    let mut per_tag_items: BTreeMap<String, Vec<Item>> = BTreeMap::new();

    for name in order {
        let Some(mut items) = groups.remove(name) else {
            continue;
        };
        let Some(tags) = item_tags.get(&(ns, name.clone())) else {
            continue;
        };
        if tags.is_empty() {
            continue;
        }
        if tags.len() == 1 {
            let tag = tags.iter().next().expect("len == 1");
            per_tag_items
                .entry(tag.clone())
                .or_default()
                .append(&mut items);
        } else {
            if tags.len() < all_tag_count {
                let attr = cfg_tags(tags);
                for it in &mut items {
                    push_item_attr(it, attr.clone());
                }
            }
            shared_items.append(&mut items);
        }
    }

    let build_file = |mut body: Vec<Item>| -> File {
        if body.is_empty() {
            return File {
                shebang: None,
                frontmatter: None,
                attrs: Vec::new(),
                items: Vec::new(),
            };
        }
        let mut items: Vec<Item> = vec![parse_quote!(
            use super::*;
        )];
        items.append(&mut body);
        let mut file = File {
            shebang: None,
            frontmatter: None,
            attrs: Vec::new(),
            items,
        };
        rewrite_type_submodule_paths(ns, &mut file, strict_only);
        file
    };

    let shared_file = build_file(shared_items);
    let mut tag_files = BTreeMap::new();
    for (tag, body) in per_tag_items {
        let file = build_file(body);
        if !file.items.is_empty() {
            tag_files.insert(tag, file);
        }
    }

    (shared_file, tag_files)
}

fn collect_type_deps(
    ns: Ns,
    items: &[Item],
    strict_names: &BTreeSet<String>,
    read_names: &BTreeSet<String>,
) -> BTreeSet<(Ns, String)> {
    struct DepCollector<'a> {
        ns: Ns,
        strict_names: &'a BTreeSet<String>,
        read_names: &'a BTreeSet<String>,
        deps: BTreeSet<(Ns, String)>,
    }

    impl<'ast> Visit<'ast> for DepCollector<'_> {
        fn visit_path(&mut self, path: &'ast Path) {
            if path.leading_colon.is_none() && !path.segments.is_empty() {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                match self.ns {
                    Ns::Strict => {
                        if segs[0] == "read"
                            && segs.len() >= 2
                            && self.read_names.contains(&segs[1])
                        {
                            self.deps.insert((Ns::Read, segs[1].clone()));
                        } else if self.strict_names.contains(&segs[0]) {
                            self.deps.insert((Ns::Strict, segs[0].clone()));
                        }
                    }
                    Ns::Read => {
                        if segs[0] == "super"
                            && segs.len() >= 2
                            && segs[1] != "super"
                            && self.strict_names.contains(&segs[1])
                        {
                            self.deps.insert((Ns::Strict, segs[1].clone()));
                        } else if self.read_names.contains(&segs[0]) {
                            self.deps.insert((Ns::Read, segs[0].clone()));
                        } else if self.strict_names.contains(&segs[0]) {
                            self.deps.insert((Ns::Strict, segs[0].clone()));
                        }
                    }
                }
            }
            visit_path(self, path);
        }
    }

    let mut collector = DepCollector {
        ns,
        strict_names,
        read_names,
        deps: BTreeSet::new(),
    };
    for it in items {
        collector.visit_item(it);
    }
    collector.deps
}

fn rewrite_type_submodule_paths(ns: Ns, file: &mut File, strict_only: &BTreeSet<String>) {
    struct Rewriter<'a> {
        ns: Ns,
        strict_only: &'a BTreeSet<String>,
    }
    impl Rewriter<'_> {
        fn rewrite_path(&self, path: &mut Path) -> usize {
            if path.leading_colon.is_some() || path.segments.is_empty() {
                return 0;
            }
            let first = path.segments[0].ident.to_string();
            let second = path.segments.get(1).map(|s| s.ident.to_string());
            match self.ns {
                Ns::Strict => {
                    if (first == "super" && second.as_deref() == Some("support"))
                        || (first == "read" && path.segments.len() >= 2)
                    {
                        let extra: PathSegment = parse_quote!(super);
                        path.segments.insert(0, extra);
                        1
                    } else {
                        0
                    }
                }
                Ns::Read => {
                    if first == "super" && second.as_deref().is_some() {
                        let extra: PathSegment = parse_quote!(super);
                        path.segments.insert(0, extra);
                        1
                    } else if self.strict_only.contains(&first) {
                        let s1: PathSegment = parse_quote!(super);
                        let s2: PathSegment = parse_quote!(super);
                        path.segments.insert(0, s2);
                        path.segments.insert(0, s1);
                        2
                    } else {
                        0
                    }
                }
            }
        }
    }
    impl VisitMut for Rewriter<'_> {
        fn visit_item_use_mut(&mut self, item_use: &mut syn::ItemUse) {
            if item_use.leading_colon.is_none()
                && let UseTree::Path(ref use_path) = item_use.tree
                && use_path.ident == "super"
            {
                let should_prepend = match self.ns {
                    Ns::Strict => matches!(
                        use_path.tree.as_ref(),
                        UseTree::Path(inner) if inner.ident == "support"
                    ),
                    Ns::Read => true,
                };
                if should_prepend {
                    let old_tree = item_use.tree.clone();
                    item_use.tree = UseTree::Path(UsePath {
                        ident: format_ident!("super"),
                        colon2_token: PathSep::default(),
                        tree: Box::new(old_tree),
                    });
                }
            }
            visit_mut::visit_item_use_mut(self, item_use);
        }

        fn visit_expr_path_mut(&mut self, expr_path: &mut syn::ExprPath) {
            if let Some(qself) = &mut expr_path.qself {
                self.visit_type_mut(&mut qself.ty);
                let added = self.rewrite_path(&mut expr_path.path);
                if added > 0 && qself.position > 0 {
                    qself.position += added;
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
                let added = self.rewrite_path(&mut type_path.path);
                if added > 0 && qself.position > 0 {
                    qself.position += added;
                }
                for seg in &mut type_path.path.segments {
                    self.visit_path_arguments_mut(&mut seg.arguments);
                }
                return;
            }
            visit_mut::visit_type_path_mut(self, type_path);
        }

        fn visit_path_mut(&mut self, path: &mut Path) {
            let _ = self.rewrite_path(path);
            visit_mut::visit_path_mut(self, path);
        }
    }
    let mut rewriter = Rewriter { ns, strict_only };
    for item in file.items.iter_mut().skip(1) {
        rewriter.visit_item_mut(item);
    }
}

fn push_item_attr(item: &mut Item, attr: Attribute) {
    match item {
        Item::Struct(s) => s.attrs.push(attr),
        Item::Enum(e) => e.attrs.push(attr),
        Item::Type(t) => t.attrs.push(attr),
        Item::Impl(i) => i.attrs.push(attr),
        Item::Fn(f) => f.attrs.push(attr),
        Item::Const(c) => c.attrs.push(attr),
        Item::Static(s) => s.attrs.push(attr),
        Item::Trait(t) => t.attrs.push(attr),
        Item::Mod(m) => m.attrs.push(attr),
        _ => {}
    }
}
