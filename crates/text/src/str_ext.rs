//! Extension methods for string slices (`&str`).

mod private {
    pub trait Sealed {}
    impl Sealed for str {}
}

/// Extension methods on [`str`] for whitespace-aware emptiness checks.
pub trait StrExt: private::Sealed {
    /// Returns `true` when the string is empty or contains only whitespace.
    #[must_use]
    fn is_blank(&self) -> bool;

    /// Returns the trimmed slice when non-blank, or `None` when empty or
    /// whitespace-only.
    #[must_use]
    fn non_blank(&self) -> Option<&str>;
}

impl StrExt for str {
    fn is_blank(&self) -> bool {
        self.trim().is_empty()
    }

    fn non_blank(&self) -> Option<&str> {
        let trimmed = self.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::StrExt;

    #[rstest]
    #[case::empty("", true, None)]
    #[case::spaces("   ", true, None)]
    #[case::tabs_and_newlines("\t\r\n", true, None)]
    #[case::plain("abc", false, Some("abc"))]
    #[case::padded("  abc \n", false, Some("abc"))]
    fn str_ext_blank_and_non_blank(
        #[case] input: &str,
        #[case] blank: bool,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(input.is_blank(), blank);
        assert_eq!(input.non_blank(), expected);
    }
}
