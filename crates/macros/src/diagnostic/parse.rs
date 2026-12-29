//! `syn 3` parser and validator for `#[derive(Diagnostic)]`.

use proc_macro2::{Span, TokenStream};
use quote::quote;
use syn::{
    Attribute, Data, DeriveInput, Error, Expr, Fields, Generics, Ident, LitInt, LitStr, Result,
    Token, braced, parenthesized,
    parse::{Parse, ParseStream},
    spanned::Spanned as _,
};

use crate::{cursor::Diagnostics, parse_inline::parse_inline_block};

/// Parsed and validated model ready for pure token emission.
pub(crate) struct DiagnosticModel {
    pub(crate) ident: Ident,
    pub(crate) generics: Generics,
    pub(crate) body: DiagnosticBody,
}

/// Struct or enum body of a derived `Diagnostic`.
pub(crate) enum DiagnosticBody {
    Struct(RecordSpec),
    Enum(Vec<VariantSpec>),
}

/// One enum variant paired with its parsed diagnostic specification.
pub(crate) struct VariantSpec {
    pub(crate) ident: Ident,
    pub(crate) record: RecordSpec,
}

/// Either a `transparent` delegating payload or a structured diagnostic record.
pub(crate) enum RecordSpec {
    Transparent {
        shape: FieldShape,
        member: Option<Ident>,
    },
    Structured(Box<StructuredSpec>),
}

/// Shape of a struct or enum variant's fields for pattern matching.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldShape {
    Named,
    Tuple,
    Unit,
}

/// Container- or variant-level metadata declared via `#[diagnostic(...)]`.
pub(crate) struct ContainerSpec {
    pub(crate) code: Option<Expr>,
    pub(crate) severity: Option<SeverityExpr>,
    pub(crate) exit_code: Option<ExitCodeExpr>,
    pub(crate) url: Option<UrlExpr>,
    pub(crate) title: Option<TokenStream>,
    pub(crate) notes: Vec<TokenStream>,
    pub(crate) helps: Vec<TokenStream>,
    pub(crate) causes: Vec<TokenStream>,
}

impl ContainerSpec {
    fn has_any(&self) -> bool {
        self.code.is_some()
            || self.severity.is_some()
            || self.exit_code.is_some()
            || self.url.is_some()
            || self.title.is_some()
            || !self.notes.is_empty()
            || !self.helps.is_empty()
            || !self.causes.is_empty()
    }
}

/// Fully parsed structured diagnostic record.
pub(crate) struct StructuredSpec {
    pub(crate) shape: FieldShape,
    pub(crate) bindings: Vec<FieldBinding>,
    pub(crate) container: ContainerSpec,
}

/// One field binding and its optional diagnostic role.
pub(crate) struct FieldBinding {
    pub(crate) member: Option<Ident>,
    pub(crate) local: Ident,
    pub(crate) role: Option<FieldRole>,
}

/// How a single field contributes to the constructed `Diagnostic`.
pub(crate) enum FieldRole {
    SourceText,
    Span {
        role: Option<SpanRoleOverride>,
        label: Option<TokenStream>,
    },
    Note,
    Help,
    Cause,
    ErrorSource,
    Url,
    Code,
    Severity,
    ExitCode,
}

/// Span role override declared on a span field.
#[derive(Clone, Copy)]
pub(crate) enum SpanRoleOverride {
    Primary,
    Secondary,
}

/// Diagnostic severity value: static keyword or arbitrary expression.
pub(crate) enum SeverityExpr {
    Static(StaticSeverity),
    Dynamic(Expr),
}

/// Built-in severity keywords accepted by `severity = ...`.
#[derive(Clone, Copy)]
pub(crate) enum StaticSeverity {
    Error,
    Warning,
    Note,
    Help,
}

/// Exit code value: compile-time validated `u8` literal or `NonZeroU8` expr.
pub(crate) enum ExitCodeExpr {
    Literal { raw: LitInt, span: Span },
    Dynamic(Expr),
}

/// Documentation URL: compile-time validated string literal or dynamic expr.
pub(crate) enum UrlExpr {
    Literal(LitStr),
    Dynamic(Expr),
}

/// Single-assignment attribute slot rejecting duplicate declarations.
struct AttrSlot<T> {
    stored: Option<T>,
}

impl<T> Default for AttrSlot<T> {
    fn default() -> Self {
        Self { stored: None }
    }
}

impl<T> AttrSlot<T> {
    fn set(&mut self, entry: T, span: Span, name: &str) -> Result<()> {
        if self.stored.is_some() {
            return Err(Error::new(
                span,
                format!("duplicate `#[diagnostic({name})]` attribute"),
            ));
        }
        self.stored = Some(entry);
        Ok(())
    }

    fn take(self) -> Option<T> {
        self.stored
    }
}

/// Parse `DeriveInput` into a validated [`DiagnosticModel`].
pub(crate) fn parse_input(input: DeriveInput) -> Result<DiagnosticModel> {
    let body = match input.data {
        Data::Struct(data) => DiagnosticBody::Struct(parse_record(
            &input.attrs,
            &data.fields,
            input.ident.span(),
        )?),
        Data::Enum(data) => {
            if has_diagnostic_attrs(&input.attrs) {
                return Err(Error::new(
                    input.ident.span(),
                    "`#[diagnostic(...)]` attributes belong on each enum variant, not the enum itself",
                ));
            }
            let variants = data
                .variants
                .into_iter()
                .map(|variant| {
                    let record =
                        parse_record(&variant.attrs, &variant.fields, variant.ident.span())?;
                    Ok(VariantSpec {
                        ident: variant.ident,
                        record,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            DiagnosticBody::Enum(variants)
        }
        Data::Union(data) => {
            return Err(Error::new_spanned(
                data.union_token,
                "`#[derive(Diagnostic)]` does not support unions",
            ));
        }
    };

    Ok(DiagnosticModel {
        ident: input.ident,
        generics: input.generics,
        body,
    })
}

fn has_diagnostic_attrs(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| attr.path().is_ident("diagnostic"))
}

fn parse_record(attrs: &[Attribute], fields: &Fields, item_span: Span) -> Result<RecordSpec> {
    let (transparent, container) = parse_container_attrs(attrs)?;
    let (shape, bindings) = parse_fields(fields)?;

    if transparent.is_some() {
        validate_transparent(&container, &bindings, item_span)?;
        let member = bindings.first().and_then(|binding| binding.member.clone());
        Ok(RecordSpec::Transparent { shape, member })
    } else {
        let has_field_code = bindings
            .iter()
            .any(|binding| matches!(binding.role, Some(FieldRole::Code)));
        if container.code.is_none() && !has_field_code {
            return Err(Error::new(
                item_span,
                r#"missing `#[diagnostic(code = "...")]` or `#[diagnostic(code)]` field"#,
            ));
        }
        Ok(RecordSpec::Structured(Box::new(StructuredSpec {
            shape,
            bindings,
            container,
        })))
    }
}

fn validate_transparent(
    container: &ContainerSpec,
    bindings: &[FieldBinding],
    item_span: Span,
) -> Result<()> {
    match (
        bindings.len() == 1,
        container.has_any() || bindings.iter().any(|binding| binding.role.is_some()),
    ) {
        (false, _) => Err(Error::new(
            item_span,
            "`#[diagnostic(transparent)]` requires a struct or variant with exactly one field",
        )),
        (true, true) => Err(Error::new(
            item_span,
            "`#[diagnostic(transparent)]` cannot be combined with other `#[diagnostic(...)]` attributes",
        )),
        (true, false) => Ok(()),
    }
}

enum ContainerClause {
    Transparent(Span),
    Code(Expr, Span),
    Severity(SeverityExpr, Span),
    ExitCode(ExitCodeExpr, Span),
    Url(UrlExpr, Span),
    Title(TokenStream, Span),
    Note(TokenStream),
    Help(TokenStream),
    Cause(TokenStream),
}

struct ContainerClauseList(Vec<ContainerClause>);

impl Parse for ContainerClauseList {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let mut clauses = Vec::new();
        while !input.is_empty() {
            clauses.push(parse_container_clause(input)?);
            let _ = input.parse::<Option<Token![,]>>()?;
        }
        Ok(Self(clauses))
    }
}

fn parse_container_clause(input: ParseStream<'_>) -> Result<ContainerClause> {
    let key: Ident = input.parse()?;
    let span = key.span();
    match key.to_string().as_str() {
        "transparent" => Ok(ContainerClause::Transparent(span)),
        "code" => Ok(ContainerClause::Code(parse_value_expr(input)?, span)),
        "severity" => Ok(ContainerClause::Severity(parse_severity(input)?, span)),
        "exit_code" => Ok(ContainerClause::ExitCode(parse_exit_code(input)?, span)),
        "url" => Ok(ContainerClause::Url(parse_url(input)?, span)),
        "title" => Ok(ContainerClause::Title(parse_inline_clause(input)?, span)),
        "note" => Ok(ContainerClause::Note(parse_inline_clause(input)?)),
        "help" => Ok(ContainerClause::Help(parse_inline_clause(input)?)),
        "cause" => Ok(ContainerClause::Cause(parse_inline_clause(input)?)),
        other => Err(Error::new(
            span,
            format!(
                "unknown `#[diagnostic({other})]` clause; expected `code`, `severity`, `exit_code`, `url`, `title`, `note`, `help`, `cause`, or `transparent`"
            ),
        )),
    }
}

fn parse_container_attrs(attrs: &[Attribute]) -> Result<(Option<Span>, ContainerSpec)> {
    let mut transparent = AttrSlot::default();
    let mut code = AttrSlot::default();
    let mut severity = AttrSlot::default();
    let mut exit_code = AttrSlot::default();
    let mut url = AttrSlot::default();
    let mut title = AttrSlot::default();
    let mut notes = Vec::new();
    let mut helps = Vec::new();
    let mut causes = Vec::new();

    for attr in attrs
        .iter()
        .filter(|attr| attr.path().is_ident("diagnostic"))
    {
        let ContainerClauseList(parsed) = attr.parse_args()?;
        for clause in parsed {
            match clause {
                ContainerClause::Transparent(span) => transparent.set(span, span, "transparent")?,
                ContainerClause::Code(expr, span) => code.set(expr, span, "code")?,
                ContainerClause::Severity(expr, span) => severity.set(expr, span, "severity")?,
                ContainerClause::ExitCode(expr, span) => exit_code.set(expr, span, "exit_code")?,
                ContainerClause::Url(expr, span) => url.set(expr, span, "url")?,
                ContainerClause::Title(tokens, span) => title.set(tokens, span, "title")?,
                ContainerClause::Note(tokens) => notes.push(tokens),
                ContainerClause::Help(tokens) => helps.push(tokens),
                ContainerClause::Cause(tokens) => causes.push(tokens),
            }
        }
    }

    Ok((
        transparent.take(),
        ContainerSpec {
            code: code.take(),
            severity: severity.take(),
            exit_code: exit_code.take(),
            url: url.take(),
            title: title.take(),
            notes,
            helps,
            causes,
        },
    ))
}

fn parse_value_expr(input: ParseStream<'_>) -> Result<Expr> {
    if input.peek(Token![=]) {
        let _eq: Token![=] = input.parse()?;
        input.parse()
    } else {
        let content;
        let _ = parenthesized!(content in input);
        content.parse()
    }
}

fn parse_severity(input: ParseStream<'_>) -> Result<SeverityExpr> {
    if input.peek(Token![=]) {
        let _eq: Token![=] = input.parse()?;
        let ident: Ident = input.parse()?;
        let static_sev = match ident.to_string().as_str() {
            "error" => StaticSeverity::Error,
            "warning" => StaticSeverity::Warning,
            "note" => StaticSeverity::Note,
            "help" => StaticSeverity::Help,
            other => {
                return Err(Error::new(
                    ident.span(),
                    format!(
                        "unknown severity `{other}`; expected `error`, `warning`, `note`, or `help` (or use `severity(expr)`)"
                    ),
                ));
            }
        };
        Ok(SeverityExpr::Static(static_sev))
    } else {
        let content;
        let _ = parenthesized!(content in input);
        Ok(SeverityExpr::Dynamic(content.parse()?))
    }
}

fn parse_exit_code(input: ParseStream<'_>) -> Result<ExitCodeExpr> {
    if input.peek(Token![=]) {
        let _eq: Token![=] = input.parse()?;
        let raw: LitInt = input.parse()?;
        let span = raw.span();
        Ok(ExitCodeExpr::Literal { raw, span })
    } else {
        let content;
        let _ = parenthesized!(content in input);
        Ok(ExitCodeExpr::Dynamic(content.parse()?))
    }
}

fn parse_url(input: ParseStream<'_>) -> Result<UrlExpr> {
    if input.peek(Token![=]) {
        let _eq: Token![=] = input.parse()?;
        let lit: LitStr = input.parse()?;
        Ok(UrlExpr::Literal(lit))
    } else {
        let content;
        let _ = parenthesized!(content in input);
        Ok(UrlExpr::Dynamic(content.parse()?))
    }
}

fn parse_inline_clause(input: ParseStream<'_>) -> Result<TokenStream> {
    let content;
    let _ = braced!(content in input);
    let raw: TokenStream = content.parse()?;
    let mut diag = Diagnostics::default();
    let block = parse_inline_block(raw, "__ctl_diag_text", &mut diag);
    let errors = diag.to_tokens();
    Ok(quote! {{ #errors #block }})
}

fn parse_fields(fields: &Fields) -> Result<(FieldShape, Vec<FieldBinding>)> {
    let shape = match fields {
        Fields::Named(_) => FieldShape::Named,
        Fields::Unnamed(_) => FieldShape::Tuple,
        Fields::Unit => FieldShape::Unit,
    };
    let bindings = fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let local = field
                .ident
                .clone()
                .unwrap_or_else(|| Ident::new(&format!("f{index}"), field.span()));
            let role = parse_field_role(&field.attrs)?;
            Ok(FieldBinding {
                member: field.ident.clone(),
                local,
                role,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((shape, bindings))
}

enum FieldClause {
    Role(FieldRole, Span),
    Label(TokenStream, Span),
}

struct FieldClauseList(Vec<FieldClause>);

impl Parse for FieldClauseList {
    fn parse(input: ParseStream<'_>) -> Result<Self> {
        let mut clauses = Vec::new();
        while !input.is_empty() {
            let key: Ident = input.parse()?;
            let span = key.span();
            let clause = match key.to_string().as_str() {
                "source_text" => FieldClause::Role(FieldRole::SourceText, span),
                "span" => FieldClause::Role(
                    FieldRole::Span {
                        role: None,
                        label: None,
                    },
                    span,
                ),
                "primary_span" => FieldClause::Role(
                    FieldRole::Span {
                        role: Some(SpanRoleOverride::Primary),
                        label: None,
                    },
                    span,
                ),
                "secondary_span" => FieldClause::Role(
                    FieldRole::Span {
                        role: Some(SpanRoleOverride::Secondary),
                        label: None,
                    },
                    span,
                ),
                "label" => FieldClause::Label(parse_inline_clause(input)?, span),
                "note" => FieldClause::Role(FieldRole::Note, span),
                "help" => FieldClause::Role(FieldRole::Help, span),
                "cause" => FieldClause::Role(FieldRole::Cause, span),
                "error_source" => FieldClause::Role(FieldRole::ErrorSource, span),
                "url" => FieldClause::Role(FieldRole::Url, span),
                "code" => FieldClause::Role(FieldRole::Code, span),
                "severity" => FieldClause::Role(FieldRole::Severity, span),
                "exit_code" => FieldClause::Role(FieldRole::ExitCode, span),
                other => {
                    return Err(Error::new(
                        span,
                        format!("unknown field attribute `#[diagnostic({other})]`"),
                    ));
                }
            };
            clauses.push(clause);
            let _ = input.parse::<Option<Token![,]>>()?;
        }
        Ok(Self(clauses))
    }
}

fn parse_field_role(attrs: &[Attribute]) -> Result<Option<FieldRole>> {
    let mut role_slot: AttrSlot<FieldRole> = AttrSlot::default();
    let mut label_slot: AttrSlot<(TokenStream, Span)> = AttrSlot::default();

    for attr in attrs
        .iter()
        .filter(|attr| attr.path().is_ident("diagnostic"))
    {
        let FieldClauseList(clauses) = attr.parse_args()?;
        for clause in clauses {
            match clause {
                FieldClause::Role(role, span) => role_slot.set(role, span, "field role")?,
                FieldClause::Label(tokens, span) => {
                    label_slot.set((tokens, span), span, "label")?;
                }
            }
        }
    }

    match (role_slot.take(), label_slot.take()) {
        (Some(FieldRole::Span { role, label: _ }), Some((label, _))) => Ok(Some(FieldRole::Span {
            role,
            label: Some(label),
        })),
        (Some(other), Some((_, span))) => Err(Error::new(
            span,
            format!(
                "`label {{ ... }}` is only valid on `span`, `primary_span`, or `secondary_span` fields (not `{}`)",
                field_role_name(&other)
            ),
        )),
        (None, Some((_, span))) => Err(Error::new(
            span,
            "`label { ... }` must accompany `span`, `primary_span`, or `secondary_span`",
        )),
        (role, None) => Ok(role),
    }
}

const fn field_role_name(role: &FieldRole) -> &'static str {
    match role {
        FieldRole::SourceText => "source_text",
        FieldRole::Span { role: _, label: _ } => "span",
        FieldRole::Note => "note",
        FieldRole::Help => "help",
        FieldRole::Cause => "cause",
        FieldRole::ErrorSource => "error_source",
        FieldRole::Url => "url",
        FieldRole::Code => "code",
        FieldRole::Severity => "severity",
        FieldRole::ExitCode => "exit_code",
    }
}
