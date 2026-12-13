//! In-memory Typst world: no filesystem or network access.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, OnceLock};

use typst::diag::{FileError, FileResult};
use typst::foundations::{Bytes, Datetime, Duration};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
pub use typst::text::FontInfo;
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};

/// Default papyros font: Atkinson Hyperlegible (SIL OFL, Braille Institute).
#[cfg(feature = "embedded-fonts")]
static ATKINSON: &[&[u8]] = &[
    include_bytes!("../fonts/AtkinsonHyperlegible-Regular.ttf"),
    include_bytes!("../fonts/AtkinsonHyperlegible-Bold.ttf"),
    include_bytes!("../fonts/AtkinsonHyperlegible-Italic.ttf"),
    include_bytes!("../fonts/AtkinsonHyperlegible-BoldItalic.ttf"),
];

#[cfg(feature = "embedded-fonts")]
struct EmbeddedFonts {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

#[cfg(feature = "embedded-fonts")]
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

static EMPTY_FONTS: LazyLock<LazyHash<FontBook>> = LazyLock::new(|| LazyHash::new(FontBook::new()));

static LIBRARY: LazyLock<LazyHash<Library>> = LazyLock::new(|| LazyHash::new(Library::default()));

pub const MAIN: &str = "/.papyros/main.typ";

/// Extract `(FontInfo, face_index)` metadata for every face in a font buffer.
///
/// Useful when building a lazy [`FontCatalog`]: metadata can be cached or
/// serialized upfront while the actual font bytes are loaded on demand.
pub fn font_infos(bytes: &[u8]) -> Vec<(FontInfo, u32)> {
    FontInfo::iter(bytes).enumerate().map(|(idx, info)| (info, idx as u32)).collect()
}

type LazyFontLoader = Arc<dyn Fn() -> Option<Bytes> + Send + Sync>;

#[derive(Clone)]
enum CatalogEntry {
    Loaded(Font),
    Lazy { info: FontInfo, index: u32, loader: LazyFontLoader },
}

/// Collection of extra fonts (eager or lazy-loaded) for [`crate::Project::prepare_with_fonts`].
///
/// Cloning is cheap (reference-counted `Arc`s), so a server can construct one
/// catalog at startup and reuse it across requests.
#[derive(Clone)]
pub struct FontCatalog {
    entries: Vec<CatalogEntry>,
    include_embedded: bool,
}

impl Default for FontCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl FontCatalog {
    /// Empty catalog. Embedded fonts are included by default when the
    /// `embedded-fonts` Cargo feature is enabled.
    pub fn new() -> Self {
        Self { entries: vec![], include_embedded: cfg!(feature = "embedded-fonts") }
    }

    /// Control whether built-in embedded fonts are included as fallback
    /// (has no effect if the `embedded-fonts` Cargo feature is disabled).
    pub fn with_embedded(mut self, include: bool) -> Self {
        self.include_embedded = include && cfg!(feature = "embedded-fonts");
        self
    }

    /// Whether embedded fonts will be included by this catalog.
    pub fn includes_embedded(&self) -> bool {
        self.include_embedded
    }

    /// Register all font faces from raw `.ttf`/`.otf`/`.ttc` bytes eagerly.
    pub fn add_bytes(&mut self, bytes: impl Into<Vec<u8>>) -> &mut Self {
        let data = Bytes::new(bytes.into());
        for font in Font::iter(data) {
            self.entries.push(CatalogEntry::Loaded(font));
        }
        self
    }

    /// Register a single font face lazily.
    ///
    /// `info` is indexed in the `FontBook` immediately; `loader` is only
    /// invoked if Typst actually selects this font face during layout, and the
    /// result is cached inside the prepared document.
    pub fn add_lazy(
        &mut self,
        info: FontInfo,
        index: u32,
        loader: impl Fn() -> Option<Vec<u8>> + Send + Sync + 'static,
    ) -> &mut Self {
        let loader: LazyFontLoader = Arc::new(move || loader().map(Bytes::new));
        self.entries.push(CatalogEntry::Lazy { info, index, loader });
        self
    }

    /// Register all faces from a lazy loader whose metadata (`infos`) was
    /// inspected upfront (for example via [`font_infos`]).
    ///
    /// All faces share a single loader callback wrapped in a `OnceLock` so the
    /// underlying font file is fetched at most once.
    pub fn add_lazy_family(
        &mut self,
        infos: impl IntoIterator<Item = (FontInfo, u32)>,
        loader: impl Fn() -> Option<Vec<u8>> + Send + Sync + 'static,
    ) -> &mut Self {
        let raw_loader = Arc::new(loader);
        let shared_bytes: Arc<OnceLock<Option<Bytes>>> = Arc::new(OnceLock::new());
        let cached: LazyFontLoader = Arc::new(move || shared_bytes.get_or_init(|| raw_loader().map(Bytes::new)).clone());
        for (info, index) in infos {
            self.entries.push(CatalogEntry::Lazy { info, index, loader: Arc::clone(&cached) });
        }
        self
    }

    /// Number of explicitly registered font faces (excluding embedded fonts).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no explicit font faces have been registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub(crate) enum FontSlot {
    Loaded(Font),
    Lazy { index: u32, loader: LazyFontLoader, loaded: OnceLock<Option<Font>> },
}

impl FontSlot {
    fn get(&self) -> Option<Font> {
        match self {
            Self::Loaded(f) => Some(f.clone()),
            Self::Lazy { index, loader, loaded } => {
                loaded.get_or_init(|| loader().and_then(|bytes| Font::new(bytes, *index))).clone()
            }
        }
    }
}

/// Cached `FontBook` + font slots for fast batch rendering (JSONL / WASM `Prepared`).
pub(crate) enum FontCache {
    /// No project or custom fonts -> point directly at the static embedded cache (O(1)).
    Embedded,
    /// No fonts at all (when embedded fonts are disabled and no custom/project fonts exist).
    Empty,
    /// Project fonts + optional catalog fonts + optional embedded fonts.
    Custom { book: LazyHash<FontBook>, slots: Vec<FontSlot> },
}

impl FontCache {
    #[cfg(test)]
    pub fn new(files: &BTreeMap<String, Bytes>, font_files: &[String]) -> Self {
        Self::with_catalog(files, font_files, None)
    }

    pub fn with_catalog(files: &BTreeMap<String, Bytes>, font_files: &[String], catalog: Option<&FontCatalog>) -> Self {
        let include_embedded = catalog.map_or(cfg!(feature = "embedded-fonts"), |c| c.include_embedded);
        let has_catalog = catalog.is_some_and(|c| !c.entries.is_empty());

        if font_files.is_empty() && !has_catalog {
            return if include_embedded { Self::Embedded } else { Self::Empty };
        }

        let mut book = FontBook::new();
        let mut slots = vec![];

        // 1. Project-local fonts (`fonts/*.ttf`) have highest priority.
        for path in font_files {
            if let Some(data) = files.get(path) {
                // Cloning `Bytes` bumps the Arc refcount without copying font data.
                for font in Font::iter(data.clone()) {
                    book.push(font.info().clone());
                    slots.push(FontSlot::Loaded(font));
                }
            }
        }

        // 2. Caller-provided catalog fonts (eager or lazy).
        if let Some(cat) = catalog {
            for entry in &cat.entries {
                match entry {
                    CatalogEntry::Loaded(font) => {
                        book.push(font.info().clone());
                        slots.push(FontSlot::Loaded(font.clone()));
                    }
                    CatalogEntry::Lazy { info, index, loader } => {
                        book.push(info.clone());
                        slots.push(FontSlot::Lazy { index: *index, loader: Arc::clone(loader), loaded: OnceLock::new() });
                    }
                }
            }
        }

        // 3. Built-in embedded fonts as fallback (if enabled).
        #[cfg(feature = "embedded-fonts")]
        if include_embedded {
            for font in &EMBEDDED.fonts {
                book.push(font.info().clone());
                slots.push(FontSlot::Loaded(font.clone()));
            }
        }
        #[cfg(not(feature = "embedded-fonts"))]
        let _ = include_embedded;

        Self::Custom { book: LazyHash::new(book), slots }
    }

    fn book(&self) -> &LazyHash<FontBook> {
        match self {
            #[cfg(feature = "embedded-fonts")]
            Self::Embedded => &EMBEDDED.book,
            #[cfg(not(feature = "embedded-fonts"))]
            Self::Embedded => &EMPTY_FONTS,
            Self::Empty => &EMPTY_FONTS,
            Self::Custom { book, .. } => book,
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        match self {
            #[cfg(feature = "embedded-fonts")]
            Self::Embedded => EMBEDDED.fonts.get(index).cloned(),
            #[cfg(not(feature = "embedded-fonts"))]
            Self::Embedded => None,
            Self::Empty => None,
            Self::Custom { slots, .. } => slots.get(index).and_then(FontSlot::get),
        }
    }
}

pub struct MemoryWorld<'a> {
    main: Source,
    /// Project files as `Bytes` (Arc): `file()` only clones the reference.
    files: &'a BTreeMap<String, Bytes>,
    attachments: &'a [Bytes],
    fonts: &'a FontCache,
    today: Option<(i32, u8, u8)>,
    block_source_reads: bool,
}

fn is_blocked_source_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".ppr") || lower.ends_with(".json") || lower.ends_with(".jsonl") || lower.ends_with(".ndjson")
}

pub fn file_id(path: &str) -> Option<FileId> {
    let vpath = VirtualPath::new(path).ok()?;
    Some(RootedPath::new(VirtualRoot::Project, vpath).intern())
}

impl<'a> MemoryWorld<'a> {
    #[allow(dead_code)]
    pub fn new(
        source: String,
        files: &'a BTreeMap<String, Bytes>,
        fonts: &'a FontCache,
        today: Option<(i32, u8, u8)>,
        block_source_reads: bool,
    ) -> Self {
        Self::with_attachments(source, files, &[], fonts, today, block_source_reads)
    }

    pub fn with_attachments(
        source: String,
        files: &'a BTreeMap<String, Bytes>,
        attachments: &'a [Bytes],
        fonts: &'a FontCache,
        today: Option<(i32, u8, u8)>,
        block_source_reads: bool,
    ) -> Self {
        let main = Source::new(file_id(MAIN).expect("valid virtual path"), source);
        Self { main, files, attachments, fonts, today, block_source_reads }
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
        if self.block_source_reads && is_blocked_source_path(path) {
            return Err(FileError::AccessDenied);
        }
        // Fast path: exact match (batch rendering requests the same assets repeatedly).
        if let Some(bytes) = self.files.get(path) {
            return Ok(bytes);
        }
        // Single rule for all paths: case-insensitive lookup (`compiler::find_path`).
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
        let rooted = id.get();
        if matches!(rooted.root(), VirtualRoot::Project) {
            let path = rooted.vpath().get_without_slash();
            if let Some(rest) = path.strip_prefix("__pp_code/") {
                return crate::codes::render_virtual_code(rest)
                    .map(Bytes::new)
                    .map_err(|msg| FileError::Other(Some(msg.into())));
            }
            if let Some(idx_str) = path.strip_prefix("__pp_attach/") {
                let idx: usize = idx_str.parse().map_err(|_| FileError::NotFound(path.into()))?;
                return self.attachments.get(idx).cloned().ok_or_else(|| FileError::NotFound(path.into()));
            }
        }
        // Clone only the Arc reference – batch rendering reuses the same files per record.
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SAMPLE_FONT: &[u8] = include_bytes!("../fonts/AtkinsonHyperlegible-Regular.ttf");

    fn bytes_files(list: &[(&str, &[u8])]) -> BTreeMap<String, Bytes> {
        list.iter().map(|(k, v)| (k.to_string(), Bytes::new(v.to_vec()))).collect()
    }

    /// Typst may request files with different casing – one rule for all paths.
    #[test]
    fn file_paths_are_case_insensitive() {
        let files = bytes_files(&[("images/logo.png", &[1u8, 2, 3])]);
        let fonts = FontCache::new(&files, &[]);
        let world = MemoryWorld::new("#let x = 1\n".to_string(), &files, &fonts, None, false);
        let id = file_id("Images/Logo.PNG").expect("valid path");
        assert_eq!(world.file(id).expect("file found").as_slice(), &[1u8, 2, 3][..]);
    }

    /// `file()` must not copy project bytes per call (Arc refcount only).
    #[test]
    fn file_bytes_are_not_copied() {
        let files = bytes_files(&[("image.png", &[1u8, 2, 3, 4])]);
        let fonts = FontCache::new(&files, &[]);
        let world = MemoryWorld::new("#let x = 1\n".to_string(), &files, &fonts, None, false);
        let id = file_id("image.png").expect("valid path");
        let a = world.file(id).expect("file found");
        let b = world.file(id).expect("file found");
        assert_eq!(a.as_slice(), &[1u8, 2, 3, 4][..]);
        assert_eq!(a.as_slice().as_ptr(), b.as_slice().as_ptr(), "bytes were copied on lookup");
    }

    /// Lazy font loader must only run when `World::font(idx)` is actually requested, and at most once.
    #[test]
    fn lazy_font_loads_on_demand_and_caches() {
        let infos = font_infos(SAMPLE_FONT);
        assert!(!infos.is_empty(), "sample font exposes at least one face");

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let mut catalog = FontCatalog::new().with_embedded(false);
        catalog.add_lazy_family(infos, move || {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            Some(SAMPLE_FONT.to_vec())
        });

        let files = BTreeMap::new();
        let cache = FontCache::with_catalog(&files, &[], Some(&catalog));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "lazy loader must not run during FontCache creation");

        let world = MemoryWorld::new("#let x = 1\n".to_string(), &files, &cache, None, false);
        assert!(world.book().families().any(|(name, _)| name.to_lowercase().contains("atkinson")));
        assert_eq!(calls.load(Ordering::SeqCst), 0, "inspecting FontBook must not trigger loader");

        let f1 = world.font(0).expect("lazy font resolves");
        let f2 = world.font(0).expect("cached lazy font resolves");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "loader must run exactly once");
        assert_eq!(f1.info().family, f2.info().family);
    }

    #[test]
    fn catalog_without_embedded_has_empty_book() {
        let catalog = FontCatalog::new().with_embedded(false);
        let files = BTreeMap::new();
        let cache = FontCache::with_catalog(&files, &[], Some(&catalog));
        let world = MemoryWorld::new("#let x = 1\n".to_string(), &files, &cache, None, false);
        assert_eq!(world.book().families().count(), 0);
        assert!(world.font(0).is_none());
    }

    #[test]
    fn render_with_lazy_font_only_succeeds() {
        let infos = font_infos(SAMPLE_FONT);
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        let mut catalog = FontCatalog::new().with_embedded(false);
        catalog.add_lazy_family(infos, move || {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            Some(SAMPLE_FONT.to_vec())
        });

        let project = crate::Project::from_source("# Hello lazy font\n");
        let prepared = project.into_prepared_with_fonts(&catalog).expect("prepare succeeds");
        assert_eq!(calls.load(Ordering::SeqCst), 0, "prepare must not trigger lazy font load");
        let out = prepared.render(&crate::Options::default()).expect("render succeeds");
        assert!(out.pdf.starts_with(b"%PDF"));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "render loads lazy font once");
        // Second render reuses cached font without calling loader again.
        let out2 = prepared.render(&crate::Options::default()).expect("second render succeeds");
        assert!(out2.pdf.starts_with(b"%PDF"));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "second render reuses cached font");
    }
}
