//! Pure, static combat snapshot calculation.

pub mod anomaly;
pub mod direct;
pub mod effects;
mod observe;
pub mod panel;
pub mod pipeline;

pub use fairy_schema as schema;

#[cfg(test)]
mod tests;
