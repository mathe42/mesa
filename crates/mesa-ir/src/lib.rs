//! Intermediate representations of Mesa.
//!
//! The L-IR describes *what* an operation computes. It is the fixed boundary
//! between the frontend and everything behind it (reference interpreter,
//! later P-IR and code generation). Its format and meaning are specified in
//! `spec/semantics.md`.

pub mod digest;
pub mod lir;
