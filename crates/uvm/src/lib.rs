//! Runs the compiled scripts of Deus Ex mods, in a closed box: a script can only reach what the game hands it through
//! `Host`. There is no way from here to files, the network or anything else of the player's computer, and every call
//! has a limit on the work it may do.
//!
//! The base game's own scripts never run: DX RUST's rules are written in Rust. A mod's class calling into the original's
//! code asks the game instead.

pub mod audit;
pub mod code;
pub mod link;
pub mod math;
pub mod name;
pub mod natives;
pub mod trouble;
pub mod value;
pub mod vm;

pub use code::{Code, Ex, St};
pub use link::{Class, Func, Program};
pub use name::Nm;
pub use value::{Obj, Val};
pub use vm::{Host, This, Vm, VmSave, Wait};
