//! Picks output names that overwrite neither the source nor an existing file.

use std::path::{Path, PathBuf};

use crate::domain::export::PlanError;

/// Returns `base` or `base (n)` for the first candidate whose derived paths are all free.
/// The source is never free, so a name equal to it takes a number.
pub(super) fn free_name(
    out_dir: &Path,
    base: &str,
    ext: &str,
    piece_count: usize,
    tag: &str,
    source: &Path,
    exists: &dyn Fn(&Path) -> bool,
) -> Result<String, PlanError> {
    let mut number = 1;
    loop {
        let name = if number == 1 {
            base.to_string()
        } else {
            format!("{base} ({number})")
        };
        let free = derived_paths(out_dir, &name, ext, piece_count, tag)
            .iter()
            .all(|path| !same_path(path, source) && !exists(path));
        if free {
            return Ok(name);
        }
        number += 1;
    }
}

/// Every path a candidate name creates: the output, its temp file and, for a merge, each piece and the concat list.
fn derived_paths(
    out_dir: &Path,
    name: &str,
    ext: &str,
    piece_count: usize,
    tag: &str,
) -> Vec<PathBuf> {
    let mut paths = vec![
        out_dir.join(format!("{name}.{ext}")),
        out_dir.join(format!("{name}{tag}partial.{ext}")),
    ];
    if piece_count > 0 {
        paths.extend(
            (1..=piece_count)
                .map(|i| out_dir.join(format!("{name}{tag}piece-{i:02}.partial.{ext}"))),
        );
        paths.push(out_dir.join(format!("{name}{tag}concat.txt")));
    }
    paths
}

/// Whether two paths name the same file, ignoring case (macOS and Windows are case-insensitive by default).
pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}
