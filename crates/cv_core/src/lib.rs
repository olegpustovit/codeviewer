//! The pure core of the code browser: the data model, name resolution, the map layout, dependency and call-flow
//! graphs, search, syntax classes, notes and change-set review. No I/O, no dependencies, so every rule is unit-tested.
pub mod color;
pub mod facts;
pub mod flow;
pub mod graph;
pub mod layout;
pub mod model;
pub mod nav;
pub mod notes;
pub mod png;
pub mod resolve;
pub mod review;
pub mod search;
pub mod syntax;
