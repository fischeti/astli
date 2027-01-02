//! What the language's operators, selects, conversions and system functions
//! give of values, for who runs code that is no constant, as a testbench:
//! constants are evaluated by the same.

pub use crate::elab::call::{computed, resize};
pub use crate::elab::expr::{
    Member, apply, compare, convert, decides, in_value, initial, logical, member, merge, not,
    operand, reduce, streamed_value, truth,
};
pub use crate::elab::format::{Site, write as write_format};
pub use crate::elab::select::{Ends, Part, Selected, Step, put, selected, take};
