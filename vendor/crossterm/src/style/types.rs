// @fork-change: native-windows-runtime | MODIFY | symbols=types | why=Carry the native Windows runtime changes on the rebased base | ref=base:ed568f8de
pub use self::{attribute::Attribute, color::Color, colored::Colored, colors::Colors};

mod attribute;
mod color;
mod colored;
mod colors;
