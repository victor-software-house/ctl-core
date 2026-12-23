//! Declarative `tdoc`/`maud`-style macros (`doc!` and `text!`) for building
//! semantic [`Document`](crate::document::Document) and
//! [`Text`](crate::document::Text) trees without string concatenation or
//! raw Markdown.

/// Internal implementation backing [`text!`](crate::document::text).
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_text {
    ($($tt:tt)*) => {{
        let mut __ctl_text = $crate::document::Text::new();
        $crate::__ctl_text_items!(__ctl_text; $($tt)*);
        __ctl_text
    }};
}

/// Build a semantic [`Text`](crate::document::Text) inline sequence in natural
/// left-to-right reading order using `maud`/`tdoc`-style semantic role blocks.
///
/// # Example
///
/// ```
/// use ctl_core::prelude::*;
///
/// let line = text! {
///     "Run " code { "pm verify" } " against " code { "pm.lock" } "."
/// };
/// assert_eq!(line.spans().len(), 5);
/// assert_eq!(line.spans()[1].role(), Role::Code);
/// ```
#[doc(inline)]
pub use crate::__ctl_text as text;

/// Internal recursive parser for [`text!`] inline elements.
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_text_items {
    ($out:ident;) => {};
    ($out:ident; code { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Code, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; id { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Id, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; metavar { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Metavar, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; muted { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Muted, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; strong { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Strong, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; b { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Strong, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; em { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Emphasis, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; i { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Emphasis, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; success { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Success, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; warning { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Warning, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; error { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Error, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; heading { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_role($crate::document::Role::Heading, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; link($url:expr) { $($inner:tt)* } $($rest:tt)*) => {
        $out = $out.append_link($url, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; @if ($cond:expr) { $($then:tt)* } else { $($else_branch:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_text_items!($out; $($then)*);
        } else {
            $crate::__ctl_text_items!($out; $($else_branch)*);
        }
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; @if ($cond:expr) { $($then:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_text_items!($out; $($then)*);
        }
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; @for ($pat:pat in $iter:expr) { $($body:tt)* } $($rest:tt)*) => {
        for $pat in $iter {
            $crate::__ctl_text_items!($out; $($body)*);
        }
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; ($expr:expr) $($rest:tt)*) => {
        $out = $out.append($expr);
        $crate::__ctl_text_items!($out; $($rest)*);
    };
    ($out:ident; $lit:literal $($rest:tt)*) => {
        $out = $out.text($lit);
        $crate::__ctl_text_items!($out; $($rest)*);
    };
}

/// Build a semantic [`Document`](crate::document::Document) tree using
/// `tdoc`/`maud`-style declarative blocks, with compile-time table arity
/// checking and zero string concatenation.
///
/// # Blocks
///
/// - `h { ... }`: heading
/// - `p { ... }`: paragraph with inline role blocks (`code`, `id`, `metavar`,
///   `muted`, `strong`/`b`, `em`/`i`, `success`, `warning`, `error`, `link`)
///   and `(expr)` splices
/// - `section("Title") { ... }` or `section { ... } { ... }`: nested section
/// - `ul { li { ... } }` and `ol { li { ... } }`: bulleted and numbered lists
///   with optional indented continuation blocks inside `li`
/// - `table { head { ... } row { ... } }` or `table(code) { ... }`: typed
///   compile-time arity-checked table
/// - `code("sh") { ... }` and `code { ... }`: tagged or plain code block
/// - `verbatim { ... }`: preformatted text
/// - `fields { "key" => "value", ... }`: aligned key/value record
/// - `notice(warning) { ... }` and `notice(error, "code") { ... }`: severity
///   notice (`success`, `warning`, `error`)
/// - `rule;` and `rule { ... }`: horizontal divider
/// - `@if (cond) { ... }`, `@for (pat in iter) { ... }`, and `(doc_expr)`:
///   control flow and splicing
///
/// # Example
///
/// ```
/// use ctl_core::prelude::*;
///
/// let page = doc! {
///     table(code) {
///         head { "Preset", "Directory", "Environment variable" }
///         row { "nu", "nu", "NU_LIB_DIRS" }
///         row { "skills", "skills", "PM_SKILLS_DIR" }
///     }
///     p {
///         "Run " code { "pm env --shell sh" } " to export active projections."
///     }
/// };
/// assert_eq!(page.blocks().len(), 2);
/// ```
///
/// Mismatched table row column counts fail to compile:
///
/// ```compile_fail
/// use ctl_core::prelude::*;
///
/// let _bad = doc! {
///     table {
///         head { "Preset", "Directory" }
///         row { "nu", "nu", "extra" }
///     }
/// };
/// ```
#[macro_export]
macro_rules! doc {
    ($($tt:tt)*) => {{
        let mut __ctl_doc = $crate::document::Document::new();
        $crate::__ctl_doc_blocks!(__ctl_doc; $($tt)*);
        __ctl_doc
    }};
}

/// Internal recursive parser for [`doc!`] block statements.
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_doc_blocks {
    ($doc:ident;) => {};
    ($doc:ident; h { $($inline:tt)* } $($rest:tt)*) => {
        $doc = $doc.heading($crate::__ctl_text! { $($inline)* });
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; p { $($inline:tt)* } $($rest:tt)*) => {
        $doc = $doc.paragraph($crate::__ctl_text! { $($inline)* });
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; section($title:expr) { $($body:tt)* } $($rest:tt)*) => {
        $doc = $doc.section($crate::document::Section::new($title, $crate::doc! { $($body)* }));
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; section { $($title:tt)* } { $($body:tt)* } $($rest:tt)*) => {
        $doc = $doc.section($crate::document::Section::new(
            $crate::__ctl_text! { $($title)* },
            $crate::doc! { $($body)* },
        ));
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; ul { $($items:tt)* } $($rest:tt)*) => {
        let mut __ctl_list = $crate::document::List::bullets();
        $crate::__ctl_list_items!(__ctl_list; $($items)*);
        $doc = $doc.list(__ctl_list);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; ol { $($items:tt)* } $($rest:tt)*) => {
        let mut __ctl_list = $crate::document::List::numbered();
        $crate::__ctl_list_items!(__ctl_list; $($items)*);
        $doc = $doc.list(__ctl_list);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; table($role:ident) { head { $($cols:tt)* } $($rows:tt)* } $($rest:tt)*) => {
        let mut __ctl_table = $crate::document::Table::new(
            $crate::__ctl_table_cols!($($cols)*)
        )
        .cell_role($crate::__ctl_role!($role));
        $crate::__ctl_table_rows!(__ctl_table; $($rows)*);
        $doc = $doc.table(__ctl_table);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; table { head { $($cols:tt)* } $($rows:tt)* } $($rest:tt)*) => {
        let mut __ctl_table = $crate::document::Table::new(
            $crate::__ctl_table_cols!($($cols)*)
        );
        $crate::__ctl_table_rows!(__ctl_table; $($rows)*);
        $doc = $doc.table(__ctl_table);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; code($lang:expr) { $src:expr } $($rest:tt)*) => {
        $doc = $doc.code_block($lang, $src);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; code { $src:expr } $($rest:tt)*) => {
        $doc = $doc.code($crate::document::CodeBlock::plain($src));
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; verbatim { $src:expr } $($rest:tt)*) => {
        $doc = $doc.verbatim($src);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; fields { $($entries:tt)* } $($rest:tt)*) => {
        let mut __ctl_fields = $crate::document::Fields::new();
        $crate::__ctl_fields_entries!(__ctl_fields; $($entries)*);
        $doc = $doc.fields(__ctl_fields);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; notice($level:ident, $code:expr) { $($inline:tt)* } $($rest:tt)*) => {
        $doc = $doc.notice(
            $crate::document::Notice::new(
                $crate::__ctl_notice_level!($level),
                $crate::__ctl_text! { $($inline)* },
            )
            .code($code),
        );
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; notice($level:ident) { $($inline:tt)* } $($rest:tt)*) => {
        $doc = $doc.notice($crate::document::Notice::new(
            $crate::__ctl_notice_level!($level),
            $crate::__ctl_text! { $($inline)* },
        ));
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; rule; $($rest:tt)*) => {
        $doc = $doc.rule(None);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; rule { $($inline:tt)* } $($rest:tt)*) => {
        $doc = $doc.rule(Some($crate::__ctl_text! { $($inline)* }));
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; @if ($cond:expr) { $($then:tt)* } else { $($else_branch:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_doc_blocks!($doc; $($then)*);
        } else {
            $crate::__ctl_doc_blocks!($doc; $($else_branch)*);
        }
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; @if ($cond:expr) { $($then:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_doc_blocks!($doc; $($then)*);
        }
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; @for ($pat:pat in $iter:expr) { $($body:tt)* } $($rest:tt)*) => {
        for $pat in $iter {
            $crate::__ctl_doc_blocks!($doc; $($body)*);
        }
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
    ($doc:ident; ($expr:expr) $($rest:tt)*) => {
        $doc = $doc.extend($expr);
        $crate::__ctl_doc_blocks!($doc; $($rest)*);
    };
}

/// Internal list-item parser for `ul { ... }` and `ol { ... }`.
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_list_items {
    ($list:ident;) => {};
    ($list:ident; li { $($body:tt)* } $($rest:tt)*) => {
        let mut __ctl_li_text = $crate::document::Text::new();
        let mut __ctl_li_body = $crate::document::Document::new();
        $crate::__ctl_li_content!(__ctl_li_text, __ctl_li_body; $($body)*);
        let mut __ctl_li = $crate::document::ListEntry::new(__ctl_li_text);
        if !__ctl_li_body.is_empty() {
            __ctl_li = __ctl_li.nested(__ctl_li_body);
        }
        $list = $list.entry(__ctl_li);
        $crate::__ctl_list_items!($list; $($rest)*);
    };
    ($list:ident; @if ($cond:expr) { $($then:tt)* } else { $($else_branch:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_list_items!($list; $($then)*);
        } else {
            $crate::__ctl_list_items!($list; $($else_branch)*);
        }
        $crate::__ctl_list_items!($list; $($rest)*);
    };
    ($list:ident; @if ($cond:expr) { $($then:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_list_items!($list; $($then)*);
        }
        $crate::__ctl_list_items!($list; $($rest)*);
    };
    ($list:ident; @for ($pat:pat in $iter:expr) { $($body:tt)* } $($rest:tt)*) => {
        for $pat in $iter {
            $crate::__ctl_list_items!($list; $($body)*);
        }
        $crate::__ctl_list_items!($list; $($rest)*);
    };
    ($list:ident; ($expr:expr) $($rest:tt)*) => {
        $list = $list.entry($expr);
        $crate::__ctl_list_items!($list; $($rest)*);
    };
}

/// Internal parser inside `li { ... }`: accumulates inline spans into `$text`
/// and transitions cleanly to nested continuation blocks in `$body` as soon as
/// any block keyword (`code(lang)`, `ul`, `ol`, `p`, `table`, `fields`,
/// `notice`, `verbatim`, `rule`, `section`) appears.
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_li_content {
    ($text:ident, $body:ident;) => {};
    ($text:ident, $body:ident; h { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; h { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; section($title:expr) { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; section($title) { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; section { $($title:tt)* } { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; section { $($title)* } { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; rule; $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; rule; $($rest)*);
    };
    ($text:ident, $body:ident; rule { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; rule { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; code($lang:expr) { $src:expr } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; code($lang) { $src } $($rest)*);
    };
    ($text:ident, $body:ident; ul { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; ul { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; ol { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; ol { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; p { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; p { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; table($role:ident) { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; table($role) { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; table { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; table { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; fields { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; fields { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; notice($($args:tt)*) { $($inner:tt)* } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; notice($($args)*) { $($inner)* } $($rest)*);
    };
    ($text:ident, $body:ident; verbatim { $src:expr } $($rest:tt)*) => {
        $crate::__ctl_doc_blocks!($body; verbatim { $src } $($rest)*);
    };
    ($text:ident, $body:ident; code { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Code, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; id { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Id, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; metavar { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Metavar, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; muted { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Muted, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; strong { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Strong, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; b { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Strong, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; em { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Emphasis, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; i { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Emphasis, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; success { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Success, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; warning { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Warning, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; error { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_role($crate::document::Role::Error, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; link($url:expr) { $($inner:tt)* } $($rest:tt)*) => {
        $text = $text.append_link($url, $crate::__ctl_text! { $($inner)* });
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; ($expr:expr) $($rest:tt)*) => {
        $text = $text.append($expr);
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
    ($text:ident, $body:ident; $lit:literal $($rest:tt)*) => {
        $text = $text.text($lit);
        $crate::__ctl_li_content!($text, $body; $($rest)*);
    };
}

/// Internal column-list parser for `table { head { ... } }`.
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_table_cols {
    ($($rest:tt)*) => {
        $crate::__ctl_table_cols_acc!([] $($rest)*)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_table_cols_acc {
    ([$($acc:expr),* $(,)?]) => {
        [$($acc),*]
    };
    ([$($acc:expr),*] code($hdr:expr) $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cols_acc!([$($acc,)* $crate::document::Column::code($hdr)] $($($rest)*)?)
    };
    ([$($acc:expr),*] id($hdr:expr) $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cols_acc!([$($acc,)* $crate::document::Column::id($hdr)] $($($rest)*)?)
    };
    ([$($acc:expr),*] numeric($hdr:expr) $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cols_acc!([$($acc,)* $crate::document::Column::numeric($hdr)] $($($rest)*)?)
    };
    ([$($acc:expr),*] ellipsis($hdr:expr) $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cols_acc!([$($acc,)* $crate::document::Column::text($hdr).ellipsis()] $($($rest)*)?)
    };
    ([$($acc:expr),*] ($col:expr) $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cols_acc!([$($acc,)* $crate::document::Column::from($col)] $($($rest)*)?)
    };
    ([$($acc:expr),*] $hdr:literal $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cols_acc!([$($acc,)* $crate::document::Column::text($hdr)] $($($rest)*)?)
    };
}

/// Internal row parser for `table { ... }`. Each `row { ... }` expands to a
/// fixed-size array of `Text`, checked at compile time against
/// `TableBuilder<N>`.
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_table_rows {
    ($table:ident;) => {};
    ($table:ident; row { $($cells:tt)* } $($rest:tt)*) => {
        $table = $table.row($crate::__ctl_table_cells!([] $($cells)*));
        $crate::__ctl_table_rows!($table; $($rest)*);
    };
    ($table:ident; @if ($cond:expr) { $($then:tt)* } else { $($else_branch:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_table_rows!($table; $($then)*);
        } else {
            $crate::__ctl_table_rows!($table; $($else_branch)*);
        }
        $crate::__ctl_table_rows!($table; $($rest)*);
    };
    ($table:ident; @if ($cond:expr) { $($then:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_table_rows!($table; $($then)*);
        }
        $crate::__ctl_table_rows!($table; $($rest)*);
    };
    ($table:ident; @for ($pat:pat in $iter:expr) { $($body:tt)* } $($rest:tt)*) => {
        for $pat in $iter {
            $crate::__ctl_table_rows!($table; $($body)*);
        }
        $crate::__ctl_table_rows!($table; $($rest)*);
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_table_cells {
    ([$($acc:expr),* $(,)?]) => {
        [$($acc),*]
    };
    ([$($acc:expr),*] { $($inline:tt)* } $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cells!([$($acc,)* $crate::__ctl_text! { $($inline)* }] $($($rest)*)?)
    };
    ([$($acc:expr),*] $cell:expr $(, $($rest:tt)*)?) => {
        $crate::__ctl_table_cells!([$($acc,)* $crate::document::Text::from($cell)] $($($rest)*)?)
    };
}

/// Internal field-row parser for `fields { ... }`.
#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_fields_entries {
    ($fields:ident;) => {};
    ($fields:ident; @if ($cond:expr) { $($then:tt)* } else { $($else_branch:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_fields_entries!($fields; $($then)*);
        } else {
            $crate::__ctl_fields_entries!($fields; $($else_branch)*);
        }
        $crate::__ctl_fields_entries!($fields; $($rest)*);
    };
    ($fields:ident; @if ($cond:expr) { $($then:tt)* } $($rest:tt)*) => {
        if $cond {
            $crate::__ctl_fields_entries!($fields; $($then)*);
        }
        $crate::__ctl_fields_entries!($fields; $($rest)*);
    };
    ($fields:ident; @for ($pat:pat in $iter:expr) { $($body:tt)* } $($rest:tt)*) => {
        for $pat in $iter {
            $crate::__ctl_fields_entries!($fields; $($body)*);
        }
        $crate::__ctl_fields_entries!($fields; $($rest)*);
    };
    ($fields:ident; $key:expr => { $($inline:tt)* } $(, $($rest:tt)*)?) => {
        $fields = $fields.row($key, $crate::__ctl_text! { $($inline)* });
        $crate::__ctl_fields_entries!($fields; $($($rest)*)?);
    };
    ($fields:ident; $key:expr => $val:expr $(, $($rest:tt)*)?) => {
        $fields = $fields.row($key, $val);
        $crate::__ctl_fields_entries!($fields; $($($rest)*)?);
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_role {
    (plain) => {
        $crate::document::Role::Plain
    };
    (heading) => {
        $crate::document::Role::Heading
    };
    (success) => {
        $crate::document::Role::Success
    };
    (warning) => {
        $crate::document::Role::Warning
    };
    (error) => {
        $crate::document::Role::Error
    };
    (metavar) => {
        $crate::document::Role::Metavar
    };
    (muted) => {
        $crate::document::Role::Muted
    };
    (code) => {
        $crate::document::Role::Code
    };
    (id) => {
        $crate::document::Role::Id
    };
    (strong) => {
        $crate::document::Role::Strong
    };
    (em) => {
        $crate::document::Role::Emphasis
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __ctl_notice_level {
    (success) => {
        $crate::document::NoticeLevel::Success
    };
    (warning) => {
        $crate::document::NoticeLevel::Warning
    };
    (error) => {
        $crate::document::NoticeLevel::Error
    };
}
