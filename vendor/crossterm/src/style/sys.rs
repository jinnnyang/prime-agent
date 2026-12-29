// @fork-change: native-windows-runtime | MODIFY | symbols=sys | why=Carry the native Windows runtime changes on the rebased base | ref=base:ed568f8de
#[cfg(windows)]
pub(crate) mod windows;
