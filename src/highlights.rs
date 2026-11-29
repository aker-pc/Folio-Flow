//! Application-owned text highlights, kept separately from the source PDF.
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::engine::DocInfo;
use crate::engine::text::HighlightSpan;
use crate::preferences;

const FORMAT_VERSION: u32 = 1;

/// How many highlight colours there are.
pub const COUNT: usize = 8;

/// Names shown in the legend until the reader renames them.
pub fn default_legend() -> [String; COUNT] {
    std::array::from_fn(|index| (index + 1).to_string())
}

/// The wash a highlight is drawn in, kept with the record so it survives
/// reopening.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    #[default]
    Yellow,
    Green,
    Blue,
    Pink,
    Orange,
    Purple,
    Teal,
    Red,
}

impl Color {
    pub const ALL: [Self; COUNT] = [
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Pink,
        Self::Orange,
        Self::Purple,
        Self::Teal,
        Self::Red,
    ];

    /// Position in [`Color::ALL`], used to look up the legend name.
    pub fn index(self) -> usize {
        match self {
            Self::Yellow => 0,
            Self::Green => 1,
            Self::Blue => 2,
            Self::Pink => 3,
            Self::Orange => 4,
            Self::Purple => 5,
            Self::Teal => 6,
            Self::Red => 7,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Yellow => "黄色",
            Self::Green => "绿色",
            Self::Blue => "蓝色",
            Self::Pink => "粉色",
            Self::Orange => "橙色",
            Self::Purple => "紫色",
            Self::Teal => "青色",
            Self::Red => "红色",
        }
    }

    pub fn rgb(self) -> u32 {
        match self {
            Self::Yellow => 0xffd54a,
            Self::Green => 0x86dd9c,
            Self::Blue => 0x86bbff,
            Self::Pink => 0xffa1cf,
            Self::Orange => 0xffb066,
            Self::Purple => 0xc9a8ff,
            Self::Teal => 0x7fd8d0,
            Self::Red => 0xff9a9a,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Highlight {
    pub id: u64,
    /// Stores written before colours were chosen have none: those are yellow.
    #[serde(default)]
    pub color: Color,
    pub spans: Vec<HighlightSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct DocumentKey {
    path: PathBuf,
    len: u64,
    modified_secs: u64,
    modified_nanos: u32,
}

impl DocumentKey {
    fn for_path(path: &Path) -> io::Result<Self> {
        let path = fs::canonicalize(path)?;
        let metadata = fs::metadata(&path)?;
        let (modified_secs, modified_nanos) = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or((0, 0), |duration| {
                (duration.as_secs(), duration.subsec_nanos())
            });

        Ok(Self {
            path,
            len: metadata.len(),
            modified_secs,
            modified_nanos,
        })
    }

    fn file_name(&self) -> String {
        const OFFSET: u128 = 0x6c62272e07bb014262b821756295c58d;
        const PRIME: u128 = 0x0000000001000000000000000000013b;

        let mut hash = OFFSET;
        let mut absorb = |byte: u8| {
            hash ^= u128::from(byte);
            hash = hash.wrapping_mul(PRIME);
        };

        for byte in self.path.as_os_str().as_encoded_bytes() {
            absorb(*byte);
        }
        for byte in self
            .len
            .to_le_bytes()
            .into_iter()
            .chain(self.modified_secs.to_le_bytes())
            .chain(self.modified_nanos.to_le_bytes())
        {
            absorb(byte);
        }

        format!("{hash:032x}.json")
    }
}

#[derive(Serialize, Deserialize)]
struct Disk {
    version: u32,
    document: DocumentKey,
    highlights: Vec<Highlight>,
}

#[derive(Debug)]
pub struct Store {
    root: PathBuf,
    document: DocumentKey,
    highlights: Vec<Highlight>,
}

impl Store {
    pub fn load(doc: &DocInfo) -> io::Result<Self> {
        let root = root()?;
        let document = DocumentKey::for_path(&doc.path)?;
        Self::load_from(root, document)
    }

    #[cfg(test)]
    pub(crate) fn load_at(root: PathBuf, doc: &DocInfo) -> io::Result<Self> {
        Self::load_from(root, DocumentKey::for_path(&doc.path)?)
    }

    /// Starts a new store after the document's pages were changed and saved.
    pub fn empty(doc: &DocInfo) -> io::Result<Self> {
        Ok(Self {
            root: root()?,
            document: DocumentKey::for_path(&doc.path)?,
            highlights: Vec::new(),
        })
    }

    fn load_from(root: PathBuf, document: DocumentKey) -> io::Result<Self> {
        let path = root.join(document.file_name());
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Self {
                    root,
                    document,
                    highlights: Vec::new(),
                });
            }
            Err(error) => return Err(error),
        };
        let disk: Disk = serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;

        if disk.version != FORMAT_VERSION || disk.document != document {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Highlight store does not belong to this document",
            ));
        }

        Ok(Self {
            root,
            document,
            highlights: disk.highlights,
        })
    }

    pub fn highlights(&self) -> &[Highlight] {
        &self.highlights
    }

    /// Takes a remapped set in memory only, as an unsaved page edit has
    /// changed the pages the records point at but not the file on disk.
    pub fn remember(&mut self, highlights: Vec<Highlight>) {
        self.highlights = highlights;
    }

    pub fn next_id(&self) -> u64 {
        self.highlights
            .iter()
            .map(|highlight| highlight.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Saves the proposed state before making it visible to the application.
    pub fn commit(&mut self, highlights: Vec<Highlight>) -> io::Result<()> {
        let path = self.root.join(self.document.file_name());
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No highlight directory"))?;
        fs::create_dir_all(parent)?;

        let bytes = serde_json::to_vec_pretty(&Disk {
            version: FORMAT_VERSION,
            document: self.document.clone(),
            highlights: highlights.clone(),
        })
        .map_err(io::Error::other)?;
        let temporary = path.with_extension("json.tmp");

        fs::write(&temporary, bytes)?;
        if let Err(error) = fs::rename(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }

        self.highlights = highlights;
        Ok(())
    }
}

fn root() -> io::Result<PathBuf> {
    preferences::config_dir()
        .map(|root| root.join("highlights"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "No user config directory"))
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;
    use crate::engine::Rect;

    fn fixture(name: &str) -> (PathBuf, PathBuf, DocumentKey) {
        let root =
            std::env::temp_dir().join(format!("folio-highlights-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let pdf = root.join("文档.pdf");
        fs::write(&pdf, b"not a real PDF").unwrap();
        let key = DocumentKey::for_path(&pdf).unwrap();
        (root.clone(), root.join("stores"), key)
    }

    fn highlight() -> Highlight {
        Highlight {
            id: 1,
            color: Color::Blue,
            spans: vec![HighlightSpan {
                page: 2,
                range: Range { start: 4, end: 9 },
                rects: vec![Rect {
                    x0: 10.0,
                    y0: 20.0,
                    x1: 110.0,
                    y1: 32.0,
                }],
            }],
        }
    }

    #[test]
    fn records_survive_reopening_and_deletion() {
        let (root, stores, key) = fixture("roundtrip");
        let mut store = Store::load_from(stores.clone(), key.clone()).unwrap();
        assert!(store.highlights().is_empty());
        assert_eq!(store.next_id(), 1);

        store.commit(vec![highlight()]).unwrap();
        let reopened = Store::load_from(stores.clone(), key.clone()).unwrap();
        assert_eq!(reopened.highlights(), &[highlight()]);
        assert_eq!(reopened.next_id(), 2);

        let mut store = reopened;
        store.commit(Vec::new()).unwrap();
        assert!(
            Store::load_from(stores, key)
                .unwrap()
                .highlights()
                .is_empty()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn records_without_a_colour_load_as_yellow() {
        let legacy: Highlight =
            serde_json::from_str(r#"{"id":3,"spans":[]}"#).expect("legacy record");
        assert_eq!(legacy.id, 3);
        assert_eq!(legacy.color, Color::Yellow);
        assert_eq!(Color::ALL.len(), COUNT);
        for (index, color) in Color::ALL.into_iter().enumerate() {
            assert_eq!(color.index(), index, "{color:?}");
        }
    }

    #[test]
    fn corrupt_or_mismatched_stores_are_rejected() {
        let (root, stores, key) = fixture("validation");
        let path = stores.join(key.file_name());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"not JSON").unwrap();
        assert_eq!(
            Store::load_from(stores.clone(), key.clone())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );

        let wrong = Disk {
            version: FORMAT_VERSION,
            document: DocumentKey {
                len: key.len + 1,
                ..key.clone()
            },
            highlights: Vec::new(),
        };
        fs::write(&path, serde_json::to_vec(&wrong).unwrap()).unwrap();
        assert_eq!(
            Store::load_from(stores, key).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_dir_all(root).unwrap();
    }
}
