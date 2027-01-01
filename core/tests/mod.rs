// Table tests are long by nature; the line-count lint adds no value here.
#![allow(clippy::too_many_lines)]
// Only the tests of the `svg` feature use some helpers.
#![cfg_attr(not(feature = "svg"), allow(dead_code))]

mod allocation;
mod converter;
#[cfg(feature = "svg")]
mod drawing;
#[cfg(feature = "tracing")]
mod log_events;
