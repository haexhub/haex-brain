//! I/O edge for sources: fetching, archiving and text extraction behind ports.

pub mod archive;
pub mod fetch;
pub mod git;
pub mod html;
pub mod license;
mod pdf_forms;
mod pdf_limits;
pub mod pdf_port;
mod pdf_unpack;
pub mod permit;
pub mod web;
