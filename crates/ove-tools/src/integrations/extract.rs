//! Unpacking a tool server's archive (`.tgz` or `.zip`) under the rules of design "Security review" 2: only plain
//! files and folders, canonical names that stay inside the target, no Windows-special names, no two names that a
//! case-insensitive disk sees as one, size and count caps, and only the server's `bin` executable.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::fail::Fail;

/// Most bytes an archive may unpack to.
pub const MAX_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
/// Most entries an archive may hold.
pub const MAX_ENTRIES: usize = 10_000;

fn refuse(why: impl Into<String>) -> Fail {
    Fail::new("integrations.archive", why.into())
}

const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// The checked relative path of an archive member, or why it is refused.
pub fn member_path(name: &str) -> Result<PathBuf, Fail> {
    let bad = |why: &str| Err(refuse(format!("the archive member {name:?} {why}")));
    if name.is_empty() || name.starts_with('/') {
        return bad("is absolute or empty");
    }
    if name.contains('\\') || name.contains(':') || name.contains('\0') {
        return bad("holds a backslash, a colon or a NUL");
    }
    let mut out = PathBuf::new();
    for seg in name.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return bad("is not in canonical form (empty, `.` or `..` segment)");
        }
        if seg.ends_with('.') || seg.ends_with(' ') {
            return bad("ends a name with a dot or a space");
        }
        let stem = seg.split('.').next().unwrap_or(seg).to_ascii_lowercase();
        if RESERVED.contains(&stem.as_str()) {
            return bad("uses a name Windows reserves");
        }
        if seg.chars().any(|c| c.is_control()) {
            return bad("holds a control character");
        }
        out.push(seg);
    }
    Ok(out)
}

/// What can never be the program a tool server starts as.
fn bad_bin(bin: &str) -> bool {
    let lower = bin.to_ascii_lowercase();
    [".cmd", ".bat", ".ps1", ".lnk", ".vbs", ".com"].iter().any(|e| lower.ends_with(e))
}

/// Writes checked members into `dest` (which must not exist), making only `bin` executable.
struct Writer<'a> {
    dest: &'a Path,
    bin: &'a str,
    seen: HashSet<String>,
    total: u64,
    entries: usize,
    found_bin: bool,
}

impl<'a> Writer<'a> {
    fn new(dest: &'a Path, bin: &'a str) -> Result<Writer<'a>, Fail> {
        if bad_bin(bin) || member_path(bin).is_err() {
            return Err(refuse(format!("the server's bin {bin:?} is not a program the app starts")));
        }
        std::fs::create_dir_all(dest).map_err(|e| refuse(format!("could not make {}: {e}", dest.display())))?;
        Ok(Writer { dest, bin, seen: HashSet::new(), total: 0, entries: 0, found_bin: false })
    }

    fn count(&mut self, name: &str, size: u64) -> Result<PathBuf, Fail> {
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(refuse(format!("the archive has more than {MAX_ENTRIES} entries")));
        }
        self.total = self.total.saturating_add(size);
        if self.total > MAX_TOTAL_BYTES {
            return Err(refuse(format!("the archive unpacks to more than {} MB", MAX_TOTAL_BYTES >> 20)));
        }
        let rel = member_path(name)?;
        // A case-insensitive disk (macOS, Windows) sees these as one name.
        if !self.seen.insert(name.to_lowercase()) {
            return Err(refuse(format!("the archive names {name:?} twice (ignoring case)")));
        }
        Ok(self.dest.join(rel))
    }

    fn dir(&mut self, name: &str) -> Result<(), Fail> {
        let path = self.count(name, 0)?;
        std::fs::create_dir_all(&path).map_err(|e| refuse(format!("could not make {}: {e}", path.display())))
    }

    fn file(&mut self, name: &str, data: &[u8]) -> Result<(), Fail> {
        let path = self.count(name, data.len() as u64)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| refuse(format!("could not make {}: {e}", parent.display())))?;
        }
        std::fs::write(&path, data).map_err(|e| refuse(format!("could not write {}: {e}", path.display())))?;
        let is_bin = name == self.bin;
        self.found_bin |= is_bin;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = if is_bin { 0o755 } else { 0o644 };
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                .map_err(|e| refuse(format!("could not set {}'s permissions: {e}", path.display())))?;
        }
        Ok(())
    }

    fn finish(self) -> Result<(), Fail> {
        if self.found_bin {
            Ok(())
        } else {
            Err(refuse(format!("the archive has no {:?} (the server's bin)", self.bin)))
        }
    }
}

fn octal(field: &[u8]) -> Result<u64, Fail> {
    let s = std::str::from_utf8(field).map_err(|_| refuse("a tar header is not ASCII"))?;
    let s = s.trim_matches(|c: char| c == '\0' || c == ' ');
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|_| refuse("a tar header's size is not a number"))
}

fn cstr(field: &[u8]) -> Result<&str, Fail> {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    std::str::from_utf8(&field[..end]).map_err(|_| refuse("a tar member's name is not UTF-8"))
}

/// Unpacks a gzipped tar into `dest`. `strip` removes a leading folder every member must be under (npm package files
/// put everything under `package/`). Only regular files and folders are accepted.
pub fn tgz(bytes: &[u8], dest: &Path, strip: Option<&str>, bin: &str) -> Result<(), Fail> {
    let mut tar = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MAX_TOTAL_BYTES + 1024 * 1024)
        .read_to_end(&mut tar)
        .map_err(|e| refuse(format!("the package file is not gzip: {e}")))?;
    let mut w = Writer::new(dest, bin)?;
    let mut off = 0usize;
    while off + 512 <= tar.len() {
        let h = &tar[off..off + 512];
        if h.iter().all(|b| *b == 0) {
            break;
        }
        let size = octal(&h[124..136])? as usize;
        let prefix = cstr(&h[345..500])?;
        let base = cstr(&h[0..100])?;
        let name = if prefix.is_empty() { base.to_string() } else { format!("{prefix}/{base}") };
        let kind = h[156];
        let data_start = off + 512;
        let data_end = data_start
            .checked_add(size)
            .filter(|e| *e <= tar.len())
            .ok_or_else(|| refuse("a tar member runs past the end"))?;
        let stripped = match strip {
            Some(s) => match name.strip_prefix(s).and_then(|r| r.strip_prefix('/')) {
                Some(r) => r.to_string(),
                None if name.trim_end_matches('/') == s && kind == b'5' => String::new(),
                None => return Err(refuse(format!("the archive member {name:?} is not under {s}/"))),
            },
            None => name.clone(),
        };
        match kind {
            b'0' | 0 => w.file(&stripped, &tar[data_start..data_end])?,
            b'5' => {
                let d = stripped.trim_end_matches('/');
                if !d.is_empty() {
                    w.dir(d)?;
                }
            }
            other => {
                return Err(refuse(format!(
                    "the archive member {name:?} has tar type {:?}: only plain files and folders",
                    other as char
                )));
            }
        }
        off = data_start + size.div_ceil(512) * 512;
    }
    w.finish()
}

/// Unpacks a zip into `dest`. Symbolic links (by their Unix mode) and encrypted entries are refused.
pub fn zip(bytes: &[u8], dest: &Path, bin: &str) -> Result<(), Fail> {
    let mut archive =
        ::zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| refuse(format!("not a zip: {e}")))?;
    let mut w = Writer::new(dest, bin)?;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|e| refuse(format!("a zip entry cannot be read: {e}")))?;
        let name = String::from_utf8(f.name_raw().to_vec()).map_err(|_| refuse("a zip entry's name is not UTF-8"))?;
        if f.encrypted() {
            return Err(refuse(format!("the zip entry {name:?} is encrypted")));
        }
        if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(refuse(format!("the zip entry {name:?} is a symbolic link")));
        }
        if f.is_dir() {
            w.dir(name.trim_end_matches('/'))?;
            continue;
        }
        if f.size() > MAX_TOTAL_BYTES {
            return Err(refuse(format!("the zip entry {name:?} is too large")));
        }
        let mut data = Vec::new();
        (&mut f)
            .take(MAX_TOTAL_BYTES + 1)
            .read_to_end(&mut data)
            .map_err(|e| refuse(format!("the zip entry {name:?} cannot be read: {e}")))?;
        w.file(&name, &data)?;
    }
    w.finish()
}

/// Puts a single downloaded executable in `dest` as `bin`.
pub fn single(bytes: &[u8], dest: &Path, bin: &str) -> Result<(), Fail> {
    let mut w = Writer::new(dest, bin)?;
    w.file(bin, bytes)?;
    w.finish()
}
