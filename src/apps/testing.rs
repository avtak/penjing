//! A folder for a test, gone when the test ends.

use super::exec::private_dir;
use super::manifest::Manifest;
use std::path::PathBuf;

/// A throwaway folder, gone at the end of the test.
pub(super) struct Tmp(pub(super) PathBuf);

impl Tmp {
    pub(super) fn new(name: &str) -> Tmp {
        Tmp(private_dir(&std::env::temp_dir(), &format!("penjing-{name}-")).unwrap())
    }
    pub(super) fn file(&self, p: &str, text: &str) -> PathBuf {
        let f = self.0.join(p);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, text).unwrap();
        f
    }
    pub(super) fn read(&self, p: &str) -> String {
        std::fs::read_to_string(self.0.join(p)).unwrap_or_else(|e| format!("({e})"))
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn tar_app(more: &str) -> Manifest {
    toml::from_str(&format!(
        "id = \"tool\"\nname = \"Tool\"\n[source]\n[install]\nkind = \"tar\"\nexec = \"tool\"\n{more}"
    ))
    .unwrap()
}
