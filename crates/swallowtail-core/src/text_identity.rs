macro_rules! text_identity {
    ($name:ident, $field:literal) => {
        #[doc = concat!("Validated, non-empty ", $field, ".")]
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(String);

        impl $name {
            #[doc = concat!("Creates a ", $field, " after rejecting blank text.")]
            pub fn new(value: impl Into<String>) -> Result<Self, $crate::ValueRequired> {
                $crate::diagnostic::required_text($field, value).map(Self)
            }

            /// Returns the validated text.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}

pub(crate) use text_identity;
