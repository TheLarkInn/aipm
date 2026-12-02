//! Integration test covering the error-propagation branch in
//! `Fs::write_file_with_parents` when `create_dir_all` fails.

use std::path::Path;

use libaipm::fs::{DirEntry, Fs};

struct FailCreateFs;

impl Fs for FailCreateFs {
    fn exists(&self, _: &Path) -> bool {
        false
    }
    fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
        Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "mock"))
    }
    fn write_file(&self, _: &Path, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn read_to_string(&self, _: &Path) -> std::io::Result<String> {
        Ok(String::new())
    }
    fn read_dir(&self, _: &Path) -> std::io::Result<Vec<DirEntry>> {
        Ok(Vec::new())
    }
}

#[test]
fn write_file_with_parents_propagates_create_dir_all_error() {
    let fs = FailCreateFs;
    let result = fs.write_file_with_parents(Path::new("parent/file.txt"), b"data");
    assert!(result.is_err());
    assert_eq!(result.err().map(|e| e.kind()), Some(std::io::ErrorKind::PermissionDenied));
}
