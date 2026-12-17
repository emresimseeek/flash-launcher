use std::fmt;

/// Stands in for a secret in `Debug` output.
#[doc(hidden)]
pub struct Redacted;

impl fmt::Debug for Redacted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// `Debug` for a struct that carries a password, code, token, path, prompt, or seed: the fields
/// before `;` as usual, every field after it as `***`. A derived `Debug` would print the sensitive
/// field into any log or panic message that formats the value.
#[macro_export]
macro_rules! redacted_debug {
    ($ty:ident { $($plain:ident),* ; $($secret:ident),+ }) => {
        impl ::std::fmt::Debug for $ty {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_struct(stringify!($ty))
                    $(.field(stringify!($plain), &self.$plain))*
                    $(.field(stringify!($secret), &$crate::redact::Redacted))+
                    .finish()
            }
        }
    };
}

pub(crate) use redacted_debug;
