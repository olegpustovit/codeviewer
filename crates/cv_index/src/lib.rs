//! Reads a repository: lists files, extracts per-file facts with tree-sitter in parallel, caches them on disk,
//! and asks git for history and change sets.
pub mod cache;
pub mod extract;
pub mod git;
pub mod lsp;
pub mod repo;
