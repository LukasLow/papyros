//! Typst-Welt im Speicher: keine Datei- oder Netzwerkzugriffe.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

/// papyros-Standardschrift: Atkinson Hyperlegible (SIL OFL, Braille Institute) – sehr gut lesbar.
static ATKINSON: &[&[u8]] = &[
    include_bytes!("../fonts/AtkinsonHyperlegible-Regular.ttf"),
    include_bytes!("../fonts/AtkinsonHyperlegible-Bold.ttf"),
    include_bytes!("../fonts/AtkinsonHyperlegible-Italic.ttf"),
    include_bytes!("../fonts/AtkinsonHyperlegible-BoldItalic.ttf"),
];

struct EmbeddedFonts {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static EMBEDDED: LazyLock<EmbeddedFonts> = LazyLock::new(|| {
    let mut book = FontBook::new();
    let mut fonts = vec![];
    for data in ATKINSON {
        for font in Font::iter(Bytes::new(*data)) {
            book.push(font.info().clone());
            fonts.push(font);
        }
    }
    for (font, info) in typst_kit::fonts::embedded() {
        book.push(info);
        fonts.push(font);
    }
    EmbeddedFonts { book: LazyHash::new(book), fonts }
});

static LIBRARY: LazyLock<LazyHash<Library>> = LazyLock::new(|| LazyHash::new(Library::default()));

pub const MAIN: &str = "/.papyros/main.typ";

/// Gecachter FontBook + Font-Liste für schnelle Serien-Kompilierung (JSONL).
pub enum FontCache {
    /// Keine eigenen Projektschriften → direkt auf den statischen Embedded-Cache zeigen (O(1)).
    Embedded,
    /// Eigene Projektschriften + Embedded-Schriften.
    Custom { book: LazyHash<FontBook>, fonts: Vec<Font> },
}

impl FontCache {
    pub fn new(files: &BTreeMap<String, Bytes>, font_files: &[String]) -> Self {
        if font_files.is_empty() {
            return Self::Embedded;
        }
        let mut book = FontBook::new();
        let mut fonts = vec![];
        for path in font_files {
            if let Some(data) = files.get(path) {
                // `Bytes` klonen = Arc-Referenz zählen, keine Kopie der Schriftdaten.
                for font in Font::iter(data.clone()) {
                    book.push(font.info().clone());
                    fonts.push(font);
                }
            }
        }
        for font in &EMBEDDED.fonts {
            book.push(font.info().clone());
            fonts.push(font.clone());
        }
        Self::Custom { book: LazyHash::new(book), fonts }
    }

    fn book(&self) -> &LazyHash<FontBook> {
        match self {
            Self::Embedded => &EMBEDDED.book,
            Self::Custom { book, .. } => book,
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        match self {
            Self::Embedded => EMBEDDED.fonts.get(index).cloned(),
            Self::Custom { fonts, .. } => fonts.get(index).cloned(),
        }
    }
}

pub struct MemoryWorld<'a> {
    main: Source,
    /// Projektdateien als `Bytes` (Arc): `file()` klont nur die Referenz.
    files: &'a BTreeMap<String, Bytes>,
    fonts: &'a FontCache,
    today: Option<(i32, u8, u8)>,
}

pub fn file_id(path: &str) -> Option<FileId> {
    let vpath = VirtualPath::new(path).ok()?;
    Some(RootedPath::new(VirtualRoot::Project, vpath).intern())
}

impl<'a> MemoryWorld<'a> {
    pub fn new(source: String, files: &'a BTreeMap<String, Bytes>, fonts: &'a FontCache, today: Option<(i32, u8, u8)>) -> Self {
        let main = Source::new(file_id(MAIN).expect("gültiger Pfad"), source);
        Self { main, files, fonts, today }
    }

    pub fn main_source(&self) -> &Source {
        &self.main
    }

    fn lookup(&self, id: FileId) -> FileResult<&'a Bytes> {
        let rooted = id.get();
        if !matches!(rooted.root(), VirtualRoot::Project) {
            return Err(FileError::AccessDenied);
        }
        let path = rooted.vpath().get_without_slash();
        // Normalfall: exakter Pfad (Serienbriefe fragen dieselben Bilder immer wieder an).
        if let Some(bytes) = self.files.get(path) {
            return Ok(bytes);
        }
        // Eine Regel für alle Dateipfade: Groß-/Kleinschreibung ist egal (siehe
        // `compiler::find_path`); geliefert wird die Datei aus dem Projekt.
        let real = crate::compiler::find_path(self.files.keys(), path);
        real.and_then(|p| self.files.get(p)).ok_or_else(|| FileError::NotFound(path.into()))
    }
}

impl World for MemoryWorld<'_> {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }

    fn book(&self) -> &LazyHash<FontBook> {
        self.fonts.book()
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            return Ok(self.main.clone());
        }
        let bytes = self.lookup(id)?;
        let text = std::str::from_utf8(bytes).map_err(|_| FileError::InvalidUtf8)?;
        Ok(Source::new(id, text.to_owned()))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == self.main.id() {
            return Ok(Bytes::from_string(self.main.clone()));
        }
        // Nur die Arc-Referenz klonen – bei Serienbriefen wird dieselbe Datei
        // (Bilder, Schriften, …) pro Datensatz erneut angefragt.
        Ok(self.lookup(id)?.clone())
    }

    fn font(&self, index: usize) -> Option<Font> {
        self.fonts.font(index)
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        let (y, m, d) = self.today?;
        Datetime::from_ymd(y, m, d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes_files(list: &[(&str, &[u8])]) -> BTreeMap<String, Bytes> {
        list.iter().map(|(k, v)| (k.to_string(), Bytes::new(v.to_vec()))).collect()
    }

    /// Typst fragt auch Dateien mit anderer Schreibweise an – eine Regel für alle Pfade.
    #[test]
    fn dateipfade_ignorieren_gross_klein() {
        let files = bytes_files(&[("bilder/logo.png", &[1u8, 2, 3])]);
        let fonts = FontCache::new(&files, &[]);
        let world = MemoryWorld::new("#let x = 1\n".to_string(), &files, &fonts, None);
        let id = file_id("Bilder/Logo.PNG").expect("gültiger Pfad");
        assert_eq!(world.file(id).expect("Datei gefunden").as_slice(), &[1u8, 2, 3][..]);
    }

    /// `file()` darf die Projektdateien nicht pro Aufruf kopieren (Serienbriefe
    /// rendern hunderte Male): zweimal gelieferte Bytes teilen dieselben Daten.
    #[test]
    fn datei_bytes_werden_nicht_kopiert() {
        let files = bytes_files(&[("bild.png", &[1u8, 2, 3, 4])]);
        let fonts = FontCache::new(&files, &[]);
        let world = MemoryWorld::new("#let x = 1\n".to_string(), &files, &fonts, None);
        let id = file_id("bild.png").expect("gültiger Pfad");
        let a = world.file(id).expect("Datei gefunden");
        let b = world.file(id).expect("Datei gefunden");
        assert_eq!(a.as_slice(), &[1u8, 2, 3, 4][..]);
        assert_eq!(a.as_slice().as_ptr(), b.as_slice().as_ptr(), "Bytes wurden bei jedem Zugriff kopiert");
    }
}
