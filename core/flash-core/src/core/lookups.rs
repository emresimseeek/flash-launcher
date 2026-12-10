//! Retired Translate and Define Word no-op stubs retained on [`Core`] for Bridge v1 ABI.

use std::sync::atomic::Ordering;

use crate::abi_lookups::LookupAnswerInput;
use crate::error::Error;

use super::Core;

impl Core {
    /// Retired no-op stub retained for Bridge v1 compatibility.
    pub fn lookup_answer(&self, _input: LookupAnswerInput<'_>) -> Result<(), Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        Ok(())
    }

    /// Retired no-op stub retained for Bridge v1 compatibility.
    pub fn clear_lookups(&self) -> Result<(), Error> {
        if self.is_closing.load(Ordering::Acquire) {
            return Err(Error::ShuttingDown);
        }
        Ok(())
    }
}
