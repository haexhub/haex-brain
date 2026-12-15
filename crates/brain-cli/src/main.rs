//! Command line tool `brain` over the workspace crates.

// The commands that use the host arrive with the next change.
#[allow(dead_code)]
mod args;
#[allow(dead_code)]
mod blobs;
#[allow(dead_code)]
mod config;
#[allow(dead_code)]
mod device;
#[allow(dead_code)]
mod error;
#[allow(dead_code)]
mod host;
#[allow(dead_code)]
mod output;
#[cfg(test)]
#[path = "support_tests.rs"]
mod test_support;

fn main() {}
