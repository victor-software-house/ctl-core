//! Zero-panic token cursor and error-accumulating diagnostic sink over
//! `proc_macro2::TokenStream`.

use litrs::StringLit as LitrsStringLit;
use proc_macro2::{Delimiter, Group, Ident, Literal, Punct, Spacing, Span, TokenStream, TokenTree};
use quote::{ToTokens as _, quote, quote_spanned};

/// Collected compile errors emitted alongside partial recovered expansions.
#[derive(Debug, Default)]
pub(crate) struct Diagnostics {
    errors: Vec<(Span, String)>,
}

impl Diagnostics {
    /// Record a compile error anchored on `span`.
    pub(crate) fn error(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push((span, message.into()));
    }

    /// Render every recorded diagnostic as a `compile_error!(...)` statement.
    pub(crate) fn to_tokens(&self) -> TokenStream {
        let mut out = TokenStream::new();
        for (span, msg) in &self.errors {
            out.extend(quote_spanned!(*span => ::core::compile_error!(#msg);));
        }
        out
    }

    /// Whether any diagnostic was recorded.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Decoded static string literal with its original token and `Span`.
#[derive(Debug, Clone)]
pub(crate) struct StringLit {
    pub(crate) decoded: String,
    pub(crate) span: Span,
    pub(crate) raw: Literal,
}

/// Index-based cursor over a flat slice of [`TokenTree`]s.
#[derive(Debug)]
pub(crate) struct Cursor {
    tokens: Vec<TokenTree>,
    pos: usize,
}

impl Cursor {
    /// Construct a cursor over `stream`.
    pub(crate) fn new(stream: TokenStream) -> Self {
        Self {
            tokens: stream.into_iter().collect(),
            pos: 0,
        }
    }

    /// True when no unread tokens remain.
    pub(crate) fn is_empty(&self) -> bool {
        self.pos >= self.tokens.len()
    }

    /// Span of the next token, or the last token, or `Span::call_site()`.
    pub(crate) fn current_span(&self) -> Span {
        self.tokens
            .get(self.pos)
            .or_else(|| self.tokens.last())
            .map_or_else(Span::call_site, TokenTree::span)
    }

    /// Peek at the token `offset` positions ahead without advancing.
    pub(crate) fn peek_n(&self, offset: usize) -> Option<&TokenTree> {
        self.tokens.get(self.pos.saturating_add(offset))
    }

    /// Peek at the next token.
    pub(crate) fn peek(&self) -> Option<&TokenTree> {
        self.peek_n(0)
    }

    /// Consume and return the next token.
    pub(crate) fn next(&mut self) -> Option<TokenTree> {
        let token = self.tokens.get(self.pos).cloned()?;
        self.pos += 1;
        Some(token)
    }

    /// Consume an identifier if the next token is one.
    pub(crate) fn eat_ident(&mut self) -> Option<Ident> {
        if let Some(TokenTree::Ident(ident)) = self.peek().cloned() {
            self.pos += 1;
            Some(ident)
        } else {
            None
        }
    }

    /// Peek at the next token as an identifier string without consuming it.
    pub(crate) fn peek_ident_str(&self) -> Option<String> {
        match self.peek() {
            Some(TokenTree::Ident(ident)) => Some(ident.to_string()),
            _ => None,
        }
    }

    /// True when the next token is punctuation `ch` (not joined to another
    /// punctuation token when `alone_only` is requested via
    /// [`Self::peek_punct`]).
    pub(crate) fn peek_punct(&self, ch: char) -> bool {
        matches!(self.peek(), Some(TokenTree::Punct(p)) if p.as_char() == ch)
    }

    /// Consume a single punctuation character `ch`.
    pub(crate) fn eat_punct(&mut self, ch: char) -> Option<Punct> {
        if let Some(TokenTree::Punct(punct)) = self.peek().cloned()
            && punct.as_char() == ch
        {
            self.pos += 1;
            return Some(punct);
        }
        None
    }

    /// Consume a two-character joined punctuation pair such as `=>`.
    pub(crate) fn eat_punct_pair(&mut self, first: char, second: char) -> Option<Span> {
        if let Some(TokenTree::Punct(p1)) = self.peek_n(0)
            && let Some(TokenTree::Punct(p2)) = self.peek_n(1)
            && p1.as_char() == first
            && p1.spacing() == Spacing::Joint
            && p2.as_char() == second
        {
            let span = p1.span();
            self.pos += 2;
            return Some(span);
        }
        None
    }

    /// True when the next token is a group with `delimiter`.
    pub(crate) fn peek_group(&self, delimiter: Delimiter) -> bool {
        matches!(self.peek(), Some(TokenTree::Group(g)) if g.delimiter() == delimiter)
    }

    /// Consume a delimited group matching `delimiter`.
    pub(crate) fn eat_group(&mut self, delimiter: Delimiter) -> Option<Group> {
        if let Some(TokenTree::Group(group)) = self.peek().cloned()
            && group.delimiter() == delimiter
        {
            self.pos += 1;
            return Some(group);
        }
        None
    }

    /// Consume a string literal (regular or raw), decoding its Rust value.
    pub(crate) fn eat_string_lit(&mut self) -> Option<StringLit> {
        if let Some(TokenTree::Literal(lit)) = self.peek().cloned()
            && let Some(decoded) = decode_string_literal(&lit)
        {
            let span = lit.span();
            self.pos += 1;
            return Some(StringLit {
                decoded,
                span,
                raw: lit,
            });
        }
        None
    }

    /// Collect all remaining tokens as a [`TokenStream`].
    pub(crate) fn rest(&mut self) -> TokenStream {
        let mut out = TokenStream::new();
        while let Some(tt) = self.next() {
            tt.to_tokens(&mut out);
        }
        out
    }

    /// Collect tokens up to (without consuming) the next `{ ... }` group.
    pub(crate) fn eat_until_brace(&mut self) -> TokenStream {
        let mut out = TokenStream::new();
        while !self.is_empty() && !self.peek_group(Delimiter::Brace) {
            if let Some(tt) = self.next() {
                tt.to_tokens(&mut out);
            }
        }
        out
    }

    /// Split a comma-separated list of expression token streams inside a group.
    pub(crate) fn split_comma_exprs(stream: TokenStream) -> Vec<TokenStream> {
        let mut items = Vec::new();
        let mut current = TokenStream::new();
        let mut has_tokens = false;
        for tt in stream {
            if let TokenTree::Punct(ref punct) = tt
                && punct.as_char() == ','
            {
                if has_tokens {
                    items.push(current);
                    current = TokenStream::new();
                    has_tokens = false;
                }
                continue;
            }
            tt.to_tokens(&mut current);
            has_tokens = true;
        }
        if has_tokens {
            items.push(current);
        }
        items
    }

    /// Collect tokens up to the next top-level `,` or `;` (consuming `,` or `;`
    /// if present).
    pub(crate) fn collect_until_sep(&mut self) -> TokenStream {
        let mut out = TokenStream::new();
        while let Some(tt) = self.peek().cloned() {
            if let TokenTree::Punct(ref punct) = tt
                && matches!(punct.as_char(), ',' | ';')
            {
                self.pos += 1;
                break;
            }
            self.pos += 1;
            tt.to_tokens(&mut out);
        }
        out
    }

    /// Collect tokens until a top-level `=>` fat arrow (consuming `=>`).
    pub(crate) fn collect_until_fat_arrow(&mut self) -> Option<TokenStream> {
        let start = self.pos;
        let mut out = TokenStream::new();
        while !self.is_empty() {
            if self.eat_punct_pair('=', '>').is_some() {
                return Some(out);
            }
            if let Some(tt) = self.next() {
                tt.to_tokens(&mut out);
            }
        }
        self.pos = start;
        None
    }
}

/// Decode a Rust string literal (`"..."`, `r"..."`, `r#"..."#`) via `litrs`.
fn decode_string_literal(lit: &Literal) -> Option<String> {
    LitrsStringLit::parse(lit.to_string())
        .ok()
        .map(LitrsStringLit::into_value)
}

/// If `stream` consists solely of one decoded Rust string literal, return it.
pub(crate) fn as_single_string_lit(stream: &TokenStream) -> Option<StringLit> {
    match classify_code_block_body(stream) {
        CodeBlockBody::SingleLiteral(lit) => Some(lit),
        CodeBlockBody::Empty
        | CodeBlockBody::MultipleLiterals { second_span: _ }
        | CodeBlockBody::Expr => None,
    }
}

/// Classification of a `code_block { ... }` or `verbatim { ... }` body.
pub(crate) enum CodeBlockBody {
    /// No tokens inside `{ ... }`.
    Empty,
    /// One decoded Rust string literal.
    SingleLiteral(StringLit),
    /// Two or more adjacent or comma-separated string literals (`"a" "b"` or
    /// `"a", "b"`), rejected in favor of a single multiline raw string literal.
    MultipleLiterals {
        /// Span of the second literal.
        second_span: Span,
    },
    /// Any other single Rust expression (variable, macro call, method chain).
    Expr,
}

/// Classify the token stream inside `code_block { ... }` or `verbatim { ... }`.
pub(crate) fn classify_code_block_body(stream: &TokenStream) -> CodeBlockBody {
    let mut iter = stream.clone().into_iter();
    match iter.next() {
        None => CodeBlockBody::Empty,
        Some(TokenTree::Literal(lit)) => {
            decode_string_literal(&lit).map_or(CodeBlockBody::Expr, |decoded| {
                match (iter.next(), iter.next()) {
                    (None, _) => CodeBlockBody::SingleLiteral(StringLit {
                        decoded,
                        span: lit.span(),
                        raw: lit,
                    }),
                    (Some(TokenTree::Literal(second)), _)
                        if decode_string_literal(&second).is_some() =>
                    {
                        CodeBlockBody::MultipleLiterals {
                            second_span: second.span(),
                        }
                    }
                    (Some(TokenTree::Punct(comma)), Some(TokenTree::Literal(second)))
                        if comma.as_char() == ',' && decode_string_literal(&second).is_some() =>
                    {
                        CodeBlockBody::MultipleLiterals {
                            second_span: second.span(),
                        }
                    }
                    (Some(_), _) => CodeBlockBody::Expr,
                }
            })
        }
        Some(_) => CodeBlockBody::Expr,
    }
}

/// Emit a dead-code probe referencing one documented symbol at its token
/// `Span`.
pub(crate) fn probe_symbol(path: &TokenStream) -> TokenStream {
    quote! {
        let _: fn() = || { let _ = #path; };
    }
}

/// Emit a dead-code recovery probe importing `module_path::*` so
/// `rust-analyzer` suggests matching keywords at `ident`'s exact `Span`.
pub(crate) fn probe_glob(module_path: &TokenStream, ident: &Ident) -> TokenStream {
    quote! {
        let _: fn() = || {
            use #module_path::*;
            let _ = #ident;
        };
    }
}

/// Emit a dead-code probe matching a struct-like enum variant for hover docs
/// and go-to-definition.
pub(crate) fn probe_struct_variant(enum_path: &TokenStream, ident: &Ident) -> TokenStream {
    quote! {
        let _: fn(#enum_path) = |__v| {
            if let #enum_path::#ident {} = __v {}
        };
    }
}

/// Emit `.ident(const { Type::from_static(#raw) })` anchored on the literal's
/// `Span` when `expr` is a single string literal, or `.ident(#expr)` otherwise.
pub(crate) fn emit_const_static_setter(
    ident: &Ident,
    expr: &TokenStream,
    type_path: &TokenStream,
    out: &mut TokenStream,
) -> Option<StringLit> {
    if let Some(lit) = as_single_string_lit(expr) {
        let raw = &lit.raw;
        let arg = quote_spanned!(lit.span => const { #type_path::from_static(#raw) });
        out.extend(quote!(.#ident(#arg)));
        return Some(lit);
    }
    out.extend(quote!(.#ident(#expr)));
    None
}
