// @fork-change: native-windows-runtime | MODIFY | symbols=file_id | why=Carry the native Windows runtime changes on the rebased base | ref=base:ed568f8de
//! The file's stable volume/file-id identity (the Windows `dev:ino`): a
//! rename keeps it, an append keeps it, a replaced file gets a fresh one —
//! exactly the inode semantics the incident-notice rotation detection (and
//! any same-file judgement) keys on. Windows references it through the
//! `GetFileInformationByHandleEx(FILE_ID_INFO)` kernel32 call as a
//! hand-declared extern wall (repo policy: pinned constants and externs,
//! no windows-sys dependency). Rust's stable metadata carries no file id on
//! Windows (`windows_by_handle` needs nightly), and NTFS "file tunneling"
//! reassigns a recreated path's creation time within its window, so the
//! cheaper metadata copies cannot answer a rotation.

use std::fs::File;

/// The volume and file id pair: unix `st_dev:st_ino` or the Windows NTFS
/// volume serial plus 128-bit file id. [`Display`](std::fmt::Display) renders
/// the stable `volume:inode` key used for rotation detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId {
    /// Unix `st_dev`, or the Windows NTFS volume serial number.
    pub volume: u64,
    /// Unix `st_ino`, or the Windows 128-bit file identifier (big-endian).
    pub inode: u128,
}

impl std::fmt::Display for FileId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}:{}", self.volume, self.inode)
    }
}

#[cfg(windows)]
#[must_use]
pub fn file_id_from_file(file: &File) -> Option<FileId> {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct FileIdInfo {
        volume_serial_number: u64,
        file_id: [u8; 16],
    }

    /// `FileIdInfo` (winbase.h) in `GetFileInformationByHandleEx`'s class enum.
    const FILE_ID_INFO_CLASS: i32 = 0x12;

    extern "system" {
        fn GetFileInformationByHandleEx(
            handle: *mut c_void,
            class: i32,
            info: *mut c_void,
            size: u32,
        ) -> i32;
    }

    let mut info = FileIdInfo {
        volume_serial_number: 0,
        file_id: [0; 16],
    };
    let Ok(size) = u32::try_from(std::mem::size_of::<FileIdInfo>()) else {
        return None;
    };
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FILE_ID_INFO_CLASS,
            std::ptr::from_mut::<FileIdInfo>(&mut info).cast::<c_void>(),
            size,
        )
    };
    (ok != 0).then(|| FileId {
        volume: info.volume_serial_number,
        inode: info
            .file_id
            .iter()
            .fold(0u128, |hash, byte| (hash << 8) | u128::from(*byte)),
    })
}

#[cfg(unix)]
#[must_use]
pub fn file_id_from_file(file: &File) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().ok()?;
    Some(FileId {
        volume: metadata.dev(),
        inode: metadata.ino().into(),
    })
}

#[cfg(not(any(unix, windows)))]
pub fn file_id_from_file(_file: &File) -> Option<FileId> {
    None
}

#[cfg(test)]
mod tests {
    use super::file_id_from_file;

    #[test]
    fn identity_stable_across_appends_and_distinguishes_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let a = dir.path().join("a.log");
        let b = dir.path().join("b.log");
        std::fs::write(&a, b"first").expect("write a");
        std::fs::write(&b, b"second").expect("write b");
        let file = std::fs::File::open(&a).expect("open a");
        let id1 = file_id_from_file(&file).expect("identity");
        drop(file);
        let file = std::fs::OpenOptions::new()
            .append(true)
            .open(&a)
            .expect("append a");
        let id2 = file_id_from_file(&file).expect("identity");
        assert_eq!(id1, id2, "appends keep the identity");
        let other = std::fs::File::open(&b).expect("open b");
        assert_ne!(
            id1,
            file_id_from_file(&other).expect("identity"),
            "distinct files"
        );
    }

    /// The rotation contract the incident-notice detection keys on: a rename
    /// keeps the identity, a recreated path is a fresh generation.
    #[test]
    fn a_rename_keeps_the_identity_and_a_replacement_releases_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("rotated.log");
        std::fs::write(&path, b"generation 1").expect("write");
        let file = std::fs::File::open(&path).expect("open");
        let id1 = file_id_from_file(&file).expect("identity");
        drop(file);

        let renamed = dir.path().join("rotated.1.log");
        std::fs::rename(&path, &renamed).expect("rename");
        let file = std::fs::File::open(&renamed).expect("open renamed");
        assert_eq!(
            id1,
            file_id_from_file(&file).expect("identity"),
            "a rename keeps the identity"
        );

        std::fs::write(&path, b"generation 2").expect("recreate");
        let file = std::fs::File::open(&path).expect("open recreated");
        assert_ne!(
            id1,
            file_id_from_file(&file).expect("identity"),
            "a replaced file gets a fresh id"
        );
    }
}
