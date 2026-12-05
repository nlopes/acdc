//! Builds the decision-record site for the upstream spec.

mod error;
mod status;
mod upstream;

pub use error::Error;
pub use status::{
    MAX_REVIEW_PERIOD_DAYS, REVIEW_WINDOW_DAYS, Status, Window, opened_from_description,
    review_status,
};
pub use upstream::{Author, EntryKind, MergeRequest, TreeEntry, Upstream};
