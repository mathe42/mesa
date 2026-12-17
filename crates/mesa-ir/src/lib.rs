//! Intermediate representations of Mesa.
//!
//! The L-IR describes *what* an operation computes. It is the fixed boundary
//! between the frontend and everything behind it (reference interpreter,
//! P-IR and code generation). Its format and meaning are specified in
//! `spec/semantics.md`.
//!
//! The P-IR describes *how* an operation computes it: access paths,
//! built-in checks and index maintenance. [`pir::lower`] derives it from
//! the L-IR; the code generator reads only the P-IR.

pub mod digest;
pub mod lir;
pub mod pir;
