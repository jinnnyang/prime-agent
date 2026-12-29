// @fork-change: native-windows-runtime | MODIFY | symbols=unix | why=Carry the native Windows runtime changes on the rebased base | ref=base:ed568f8de
#[cfg(feature = "event-stream")]
pub(crate) mod waker;

#[cfg(feature = "events")]
pub(crate) mod parse;
