//! Syntaxbaum einer `.prs`-Datei.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// Blockelemente (Absätze, Überschriften, Listen …).
#[derive(Debug, Clone)]
pub enum Block {
    Heading { level: u8, body: Vec<Inline>, label: Option<String>, line: usize },
    Paragraph { body: Vec<Inline>, line: usize },
    List { ordered: bool, start: u32, items: Vec<Vec<Block>>, line: usize },
    Quote { body: Vec<Block>, line: usize },
    Code { lang: Option<String>, text: String, line: usize },
    Math { tex: String, label: Option<String>, line: usize },
    Table { aligns: Vec<Align>, header: Vec<Vec<Inline>>, rows: Vec<Vec<Vec<Inline>>>, line: usize },
    Rule { line: usize },
    /// Strukturknoten (Element, if, each …) auf eigener Zeile.
    Item(Box<Item>),
}

/// Inline-Elemente innerhalb eines Absatzes.
#[derive(Debug, Clone)]
pub enum Inline {
    Text(String),
    Strong(Vec<Inline>),
    Emph(Vec<Inline>),
    /// `~~durchgestrichen~~` (GFM)
    Strike(Vec<Inline>),
    Code(String),
    Math(String),
    Link { url: String, body: Vec<Inline> },
    Image { src: String, alt: String, width: Option<String>, line: usize },
    /// `[@key, S. 12; @other]`
    Cite(Vec<(String, Option<String>)>),
    /// `@abb-hexagon`
    Ref(String),
    /// `^[Text]`
    Footnote(Vec<Inline>),
    /// `[^1]`
    FootnoteRef { id: String, line: usize },
    LineBreak,
    SoftBreak,
    Item(Box<Item>),
}

/// Strukturknoten: Elemente, Steuerblöcke, Ausdrücke.
#[derive(Debug, Clone)]
pub enum Item {
    Element(Element),
    If { branches: Vec<(String, Vec<Block>)>, otherwise: Option<Vec<Block>>, line: usize },
    Each { list: String, item: String, index: Option<String>, body: Vec<Block>, line: usize },
    Let { name: String, expr: String, line: usize },
    Expr { expr: String, line: usize },
    Raw { code: String, line: usize },
    /// `<svg …>…</svg>` (vollständiger Quelltext) oder `<svg src="datei.svg"/>` (leer)
    Svg { source: String, attrs: Vec<Attr>, line: usize },
    /// Stelle der automatischen Bibliografie. Das Codegen hängt diesen Knoten ans
    /// Ende des Dokumentinhalts und setzt dort den `#std.bibliography(…)`-Aufruf ein.
    BibPlatzhalter,
}

#[derive(Debug, Clone)]
pub struct Element {
    pub name: String,
    pub attrs: Vec<Attr>,
    pub children: Vec<Block>,
    pub self_closing: bool,
    pub block: bool,
    pub line: usize,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&Attr> {
        let wanted = crate::compiler::norm_key(name);
        self.attrs.iter().find(|a| crate::compiler::norm_key(&a.name) == wanted)
    }

    pub fn attr_str(&self, name: &str) -> Option<&str> {
        match &self.attr(name)?.value {
            AttrValue::Str(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Attr {
    pub name: String,
    pub value: AttrValue,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub enum AttrValue {
    /// `name="text"`
    Str(String),
    /// `name={ausdruck}` oder `name="a {x} b"` (bereits als Ausdruck zusammengesetzt)
    Expr(String),
    /// `name`
    Flag,
}
