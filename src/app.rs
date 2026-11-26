use crate::edit::{self, Block, Change};
use crate::fonts::{self, Available, Face};
use crate::markdown::{self, LineKind};
use crate::pdf;
use crate::recent;
use crate::style::{self, Deco, Env, Look, Mode, Palette};
use eframe::egui::{
    self, text::CCursor, text::CCursorRange, text::LayoutJob, Align, Color32, ColorImage, CornerRadius, Frame, Id, Key,
    KeyboardShortcut, Layout, Margin, Modifiers, Pos2, Rect, RichText, Shadow, Shape, Stroke, TextEdit, TextureHandle,
    TextureOptions, Vec2, ViewportCommand,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const SAMPLE: &str = "# Welcome to Markdown Writer

What you see is what you get: write with **bold**, *italic* and headings, and the page shows the finished result. The Markdown underneath is saved for you, and never gets in the way.

## Things to try

- Select some words and press **B** or *I* in the toolbar
- Press Enter at the end of a list item to start the next one
  - Press Tab to nest an item, Shift+Tab to bring it back
- Click a heading in the outline to jump to it

### A short to-do list

- [x] Open a document
- [ ] Write the first draft
- [ ] Export it as a PDF

> Good writing is rewriting. Keep the first draft simple.

| Feature | Where to find it |
| --- | --- |
| Tables | Insert menu: Table, then Tab between cells |
| Pictures | Insert menu: Picture |
| PDF | File menu: Export as PDF |

1. Numbered lists count for you
2. Links look like [this sample link](https://example.com)
3. Strike through ~~old ideas~~ when plans change

```
fn main() {
    println!(\"Code blocks keep their spacing\");
}
```

---

Switch to **Markdown** to see and edit every symbol, or **Reading** for the finished page.";

const EDITOR_ID: &str = "md-editor";

#[derive(Clone)]
enum Pending {
    New,
    Open(Option<PathBuf>),
    Quit,
}

struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
    done: Arc<AtomicBool>,
}

enum Picture {
    Loaded { tex: TextureHandle, rgba: Arc<ColorImage> },
    Failed,
}

struct LinkDialog {
    label: String,
    url: String,
    /// Byte range of an existing link being changed.
    replace: Option<(usize, usize)>,
    /// Character selection to replace when adding a new link.
    sel: (usize, usize),
    focused: bool,
}

/// Optional starting choices given on the command line.
#[derive(Default)]
pub struct Startup {
    pub dark: bool,
    pub view: Option<String>,
    /// Export the document to this PDF and quit (used for testing).
    pub export_pdf: Option<PathBuf>,
}

pub struct EditorApp {
    text: String,
    saved_text: String,
    path: Option<PathBuf>,
    mode: Mode,
    dark: bool,
    face: Face,
    size: f32,
    show_outline: bool,
    fonts: Available,
    pending: Option<Pending>,
    allow_close: bool,
    message: Option<(String, f64)>,
    title: String,
    scroll_to: Option<usize>,
    shot: Option<Shot>,
    first_frame: bool,
    applied_dark: Option<bool>,
    pictures: HashMap<String, Picture>,
    /// Which characters were hidden symbols in the last frame.
    mask: Vec<bool>,
    link: Option<LinkDialog>,
    export_pdf: Option<PathBuf>,
    scroll_top: bool,
    /// Recently used documents, newest first.
    recent: Vec<PathBuf>,
    /// Picture-taking or test export: don't touch the recent list.
    quiet: bool,
}

impl EditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>, screenshot: Option<PathBuf>, start: Startup) -> Self {
        let fonts = fonts::install(&cc.egui_ctx);
        let quiet = screenshot.is_some() || start.export_pdf.is_some();
        let mut app = Self {
            text: SAMPLE.to_string(),
            saved_text: SAMPLE.to_string(),
            path: None,
            mode: match start.view.as_deref() {
                Some("source") | Some("markdown") => Mode::Source,
                Some("reading") => Mode::Reading,
                _ => Mode::Live,
            },
            dark: start.dark,
            face: Face::Sans,
            size: 17.0,
            show_outline: true,
            fonts,
            pending: None,
            allow_close: false,
            message: None,
            title: String::new(),
            scroll_to: None,
            shot: screenshot.map(|path| Shot {
                path,
                frames: 0,
                requested: false,
                done: Arc::new(AtomicBool::new(false)),
            }),
            first_frame: true,
            applied_dark: None,
            pictures: HashMap::new(),
            mask: Vec::new(),
            link: None,
            export_pdf: start.export_pdf,
            scroll_top: false,
            recent: recent::load(),
            quiet,
        };
        if let Some(p) = open {
            if app.load(p.clone()) && !app.quiet {
                recent::push(&mut app.recent, &p);
            }
        }
        app
    }

    fn palette(&self) -> Palette {
        if self.dark {
            Palette::dark()
        } else {
            Palette::light()
        }
    }

    fn look(&self) -> Look {
        Look {
            palette: self.palette(),
            face: self.face,
            size: self.size,
            fonts: self.fonts,
            unit: 1.0,
        }
    }

    fn dirty(&self) -> bool {
        self.text != self.saved_text
    }

    fn doc_name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled.md".into())
    }

    fn doc_stem(&self) -> String {
        let n = self.doc_name();
        n.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(n)
    }

    fn say(&mut self, ctx: &egui::Context, msg: impl Into<String>) {
        self.message = Some((msg.into(), ctx.input(|i| i.time) + 4.0));
    }

    // ------------------------------------------------------------ files

    fn load(&mut self, p: PathBuf) -> bool {
        match std::fs::read(&p) {
            Ok(bytes) => {
                let t = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                self.text = t.clone();
                self.saved_text = t;
                self.path = Some(p);
                self.scroll_top = true;
                self.message = None;
                self.pictures.clear();
                self.mask.clear();
                true
            }
            Err(e) => {
                self.message = Some((format!("Couldn't open the file: {e}"), f64::MAX));
                false
            }
        }
    }

    fn do_new(&mut self, ctx: &egui::Context) {
        self.text.clear();
        self.saved_text.clear();
        self.path = None;
        self.pictures.clear();
        self.mask.clear();
        self.set_cursor(ctx, (0, 0));
        self.say(ctx, "New document");
    }

    fn do_open(&mut self, ctx: &egui::Context, path: Option<PathBuf>) {
        let path = path.or_else(|| {
            rfd::FileDialog::new()
                .add_filter("Markdown", &["md", "markdown", "mdown", "txt"])
                .add_filter("All files", &["*"])
                .pick_file()
        });
        if let Some(p) = path {
            if self.load(p.clone()) {
                if !self.quiet {
                    recent::push(&mut self.recent, &p);
                }
                self.set_cursor(ctx, (0, 0));
                let n = self.doc_name();
                self.say(ctx, format!("Opened {n}"));
            } else if self.recent.contains(&p) {
                recent::remove(&mut self.recent, &p);
                self.say(ctx, "That file couldn't be found, so it was taken off the recent list");
            }
        }
    }

    /// Returns true when the document was written.
    fn save(&mut self, ctx: &egui::Context, force_dialog: bool) -> bool {
        let path = if force_dialog || self.path.is_none() {
            rfd::FileDialog::new()
                .add_filter("Markdown", &["md"])
                .set_file_name(self.doc_name())
                .save_file()
        } else {
            self.path.clone()
        };
        let Some(p) = path else { return false };
        match std::fs::write(&p, &self.text) {
            Ok(()) => {
                self.saved_text = self.text.clone();
                if self.path.as_ref().map(|o| o.parent()) != Some(p.parent()) {
                    self.pictures.clear();
                }
                if !self.quiet {
                    recent::push(&mut self.recent, &p);
                }
                self.path = Some(p);
                let n = self.doc_name();
                self.say(ctx, format!("Saved {n}"));
                true
            }
            Err(e) => {
                self.say(ctx, format!("Couldn't save: {e}"));
                false
            }
        }
    }

    fn export_html(&mut self, ctx: &egui::Context) {
        let stem = self.doc_stem();
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Web page", &["html"])
            .set_file_name(format!("{stem}.html"))
            .save_file()
        {
            let html = markdown::to_html(&self.text, &stem);
            match std::fs::write(&p, html) {
                Ok(()) => self.say(ctx, "Exported as a web page"),
                Err(e) => self.say(ctx, format!("Couldn't export: {e}")),
            }
        }
    }

    fn pdf_bytes(&mut self, ctx: &egui::Context) -> Vec<u8> {
        self.ensure_pictures(ctx);
        // Lay out four times larger, then scale down: keeps letter spacing exact.
        let scale = 4.0;
        let look = Look {
            palette: Palette::light(),
            face: self.face,
            size: 11.0 * scale,
            fonts: self.fonts,
            unit: scale * 0.75,
        };
        let wrap = pdf::content_width() * scale;
        let sizes = self.picture_sizes();
        let measure = |job: LayoutJob| ctx.fonts_mut(|f| f.layout_job(job)).size().x;
        let env = Env {
            measure: &measure,
            images: &sizes,
        };
        let job = style::layout(&self.text, &look, Mode::Reading, wrap, &env);
        let galley = ctx.fonts_mut(|f| f.layout_job(job));
        let lines = markdown::lines(&self.text);
        let decos = style::decorations(&self.text, &lines, &galley, Pos2::ZERO, wrap, &look, Mode::Reading, &sizes);
        let imgs: HashMap<String, Arc<ColorImage>> = self
            .pictures
            .iter()
            .filter_map(|(k, v)| match v {
                Picture::Loaded { rgba, .. } => Some((k.clone(), rgba.clone())),
                Picture::Failed => None,
            })
            .collect();
        pdf::render(&galley, &decos, &imgs, &self.doc_stem(), look.palette.muted, 1.0 / scale)
    }

    fn export_pdf(&mut self, ctx: &egui::Context, to: Option<PathBuf>) {
        let stem = self.doc_stem();
        let path = to.or_else(|| {
            rfd::FileDialog::new()
                .add_filter("PDF document", &["pdf"])
                .set_file_name(format!("{stem}.pdf"))
                .save_file()
        });
        if let Some(p) = path {
            let bytes = self.pdf_bytes(ctx);
            match std::fs::write(&p, bytes) {
                Ok(()) => self.say(ctx, "Exported as PDF"),
                Err(e) => self.say(ctx, format!("Couldn't export: {e}")),
            }
        }
    }

    fn request(&mut self, ctx: &egui::Context, action: Pending) {
        if self.dirty() {
            self.pending = Some(action);
        } else {
            self.run(ctx, action);
        }
    }

    fn run(&mut self, ctx: &egui::Context, action: Pending) {
        match action {
            Pending::New => self.do_new(ctx),
            Pending::Open(p) => self.do_open(ctx, p),
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    // ------------------------------------------------------------ pictures

    fn resolve_picture(&self, url: &str) -> Option<PathBuf> {
        if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("data:") {
            return None;
        }
        let u = url.strip_prefix("file://").unwrap_or(url).replace("%20", " ");
        let p = PathBuf::from(u);
        if p.is_absolute() {
            return Some(p);
        }
        match self.path.as_ref().and_then(|d| d.parent()) {
            Some(dir) => Some(dir.join(p)),
            None => std::env::current_dir().ok().map(|d| d.join(p)),
        }
    }

    fn ensure_pictures(&mut self, ctx: &egui::Context) {
        if !self.text.contains("![") {
            return;
        }
        for l in markdown::lines(&self.text) {
            if l.kind != LineKind::Paragraph {
                continue;
            }
            let raw = &self.text[l.range.clone()];
            let Some((_, url)) = markdown::image_line(&raw[l.content_start.min(raw.len())..]) else { continue };
            if self.pictures.contains_key(&url) {
                continue;
            }
            let entry = self
                .resolve_picture(&url)
                .and_then(|p| image::open(p).ok())
                .map(|img| {
                    let img = if img.width() > 1600 || img.height() > 1600 { img.thumbnail(1600, 1600) } else { img };
                    let rgba = img.to_rgba8();
                    let ci = Arc::new(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()));
                    let tex = ctx.load_texture(format!("pic:{url}"), (*ci).clone(), TextureOptions::LINEAR);
                    Picture::Loaded { tex, rgba: ci }
                })
                .unwrap_or(Picture::Failed);
            self.pictures.insert(url, entry);
        }
    }

    fn picture_sizes(&self) -> HashMap<String, [usize; 2]> {
        self.pictures
            .iter()
            .filter_map(|(k, v)| match v {
                Picture::Loaded { rgba, .. } => Some((k.clone(), rgba.size)),
                Picture::Failed => None,
            })
            .collect()
    }

    fn insert_picture(&mut self, ctx: &egui::Context) {
        let Some(p) = rfd::FileDialog::new()
            .add_filter("Pictures", &["png", "jpg", "jpeg", "gif"])
            .pick_file()
        else {
            return;
        };
        let rel = self
            .path
            .as_ref()
            .and_then(|d| d.parent())
            .and_then(|dir| p.strip_prefix(dir).ok().map(|r| r.to_path_buf()))
            .unwrap_or_else(|| p.clone());
        let addr = rel.to_string_lossy().replace('\\', "/").replace(' ', "%20");
        let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "picture".into());
        let md = format!("![{name}]({addr})");
        self.apply(ctx, |t, s| {
            let at = s.0.max(s.1);
            let bi = edit::byte_at(t, at);
            let ls = t[..bi].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let le = t[bi..].find('\n').map(|i| bi + i).unwrap_or(t.len());
            let empty = t[ls..le].trim().is_empty();
            let (pos, ins) = if empty { (ls, format!("{md}\n")) } else { (le, format!("\n\n{md}\n")) };
            let pc = edit::char_at(t, pos);
            t.insert_str(pos, &ins);
            let c = pc + ins.chars().count();
            Change { sel: (c, c) }
        });
    }

    // ------------------------------------------------------------ editing helpers

    fn editor_id() -> Id {
        Id::unique(EDITOR_ID)
    }

    fn selection(&self, ctx: &egui::Context) -> (usize, usize) {
        let len = self.text.chars().count();
        egui::TextEdit::load_state(ctx, Self::editor_id())
            .and_then(|s| s.cursor.char_range())
            .map(|r| (r.secondary.index.0.min(len), r.primary.index.0.min(len)))
            .unwrap_or((len, len))
    }

    fn set_cursor(&self, ctx: &egui::Context, sel: (usize, usize)) {
        let id = Self::editor_id();
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(sel.0), CCursor::new(sel.1))));
        egui::TextEdit::store_state(ctx, id, state);
        ctx.memory_mut(|m| m.request_focus(id));
    }

    fn apply(&mut self, ctx: &egui::Context, f: impl FnOnce(&mut String, (usize, usize)) -> Change) {
        if self.mode == Mode::Reading {
            self.mode = Mode::Live;
        }
        let sel = self.selection(ctx);
        let ch = f(&mut self.text, sel);
        self.set_cursor(ctx, ch.sel);
    }

    fn bold(&mut self, ctx: &egui::Context) {
        self.apply(ctx, |t, s| edit::wrap(t, s, "**", "**", "bold text"));
    }
    fn italic(&mut self, ctx: &egui::Context) {
        self.apply(ctx, |t, s| edit::wrap(t, s, "*", "*", "italic text"));
    }
    fn strike(&mut self, ctx: &egui::Context) {
        self.apply(ctx, |t, s| edit::wrap(t, s, "~~", "~~", "struck text"));
    }
    fn code(&mut self, ctx: &egui::Context) {
        self.apply(ctx, |t, s| edit::wrap(t, s, "`", "`", "code"));
    }
    fn block(&mut self, ctx: &egui::Context, b: Block) {
        self.apply(ctx, |t, s| edit::set_block(t, s, b));
    }
    fn insert(&mut self, ctx: &egui::Context, text: &'static str, offset: usize) {
        self.apply(ctx, |t, s| edit::insert_block(t, s.0.max(s.1), text, offset));
    }
    fn insert_table(&mut self, ctx: &egui::Context) {
        self.insert(ctx, "| Column 1 | Column 2 | Column 3 |\n| --- | --- | --- |\n|   |   |   |", 2);
    }
    fn add_column(&mut self, ctx: &egui::Context) {
        let sel = self.selection(ctx);
        if let Some(ch) = edit::table_add_column(&mut self.text, sel.1) {
            self.set_cursor(ctx, ch.sel);
        } else {
            self.say(ctx, "Put the cursor in a table first");
        }
    }
    fn add_row(&mut self, ctx: &egui::Context) {
        let sel = self.selection(ctx);
        if let Some(ch) = edit::table_enter(&mut self.text, sel.1) {
            self.set_cursor(ctx, ch.sel);
        } else {
            self.say(ctx, "Put the cursor in a table first");
        }
    }

    fn open_link_dialog(&mut self, ctx: &egui::Context) {
        if self.mode == Mode::Reading {
            self.mode = Mode::Live;
        }
        let sel = self.selection(ctx);
        let (a, b) = (sel.0.min(sel.1), sel.0.max(sel.1));
        let byte = edit::byte_at(&self.text, b);
        if let Some((s, e, label, url)) = markdown::link_at(&self.text, byte) {
            self.link = Some(LinkDialog {
                label: markdown::plain_text(&label),
                url,
                replace: Some((s, e)),
                sel,
                focused: false,
            });
        } else {
            let picked: String = self.text.chars().skip(a).take(b - a).collect();
            let looks_like_url = picked.starts_with("http://") || picked.starts_with("https://");
            self.link = Some(LinkDialog {
                label: if looks_like_url { String::new() } else { picked.clone() },
                url: if looks_like_url { picked } else { "https://".into() },
                replace: None,
                sel: (a, b),
                focused: false,
            });
        }
    }

    fn link_dialog(&mut self, ctx: &egui::Context) {
        let Some(dlg) = &mut self.link else { return };
        let mut result: Option<Option<String>> = None; // Some(Some(md)) apply, Some(None) cancel
        let mut remove = false;
        egui::Modal::new(Id::unique("link-dialog")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(if dlg.replace.is_some() { "Edit link" } else { "Add link" });
            ui.add_space(6.0);
            egui::Grid::new("link-grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("Text");
                let r = ui.add(TextEdit::singleline(&mut dlg.label).desired_width(280.0).hint_text("Words to show"));
                if !dlg.focused {
                    if dlg.label.is_empty() {
                        r.request_focus();
                    }
                }
                ui.end_row();
                ui.label("Address");
                let r2 = ui.add(TextEdit::singleline(&mut dlg.url).desired_width(280.0).hint_text("https://…"));
                if !dlg.focused {
                    if !dlg.label.is_empty() {
                        r2.request_focus();
                    }
                    dlg.focused = true;
                }
                ui.end_row();
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let ok = ui.button("  OK  ").clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                if ok {
                    let url = dlg.url.trim().to_string();
                    let label = if dlg.label.trim().is_empty() { url.clone() } else { dlg.label.trim().to_string() };
                    if url.is_empty() || url == "https://" {
                        result = Some(Some(label));
                    } else {
                        result = Some(Some(format!("[{label}]({})", url.replace(' ', "%20"))));
                    }
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    result = Some(None);
                }
                if dlg.replace.is_some() && ui.button("Remove link").clicked() {
                    remove = true;
                    result = Some(Some(dlg.label.clone()));
                }
            });
        });
        let _ = remove;
        if let Some(r) = result {
            let dlg = self.link.take().unwrap();
            if let Some(md) = r {
                let (start, end) = match dlg.replace {
                    Some((s, e)) => (s, e),
                    None => (edit::byte_at(&self.text, dlg.sel.0), edit::byte_at(&self.text, dlg.sel.1)),
                };
                self.text.replace_range(start..end, &md);
                let c = edit::char_at(&self.text, start) + md.chars().count();
                self.set_cursor(ctx, (c, c));
            } else {
                self.set_cursor(ctx, dlg.sel);
            }
        }
    }

    /// Formatting at the cursor, for lighting up toolbar buttons.
    fn current_format(&self, ctx: &egui::Context) -> (markdown::Flags, Option<LineKind>, bool) {
        let (_, c) = self.selection(ctx);
        let b = edit::byte_at(&self.text, c);
        let lines = markdown::lines(&self.text);
        let Some(l) = lines.iter().find(|l| b >= l.range.start && b <= l.range.end) else {
            return (Default::default(), None, false);
        };
        let raw = &self.text[l.range.clone()];
        let cs = l.content_start.min(raw.len());
        let off = (b - l.range.start).saturating_sub(cs);
        if b - l.range.start < cs || matches!(l.kind, LineKind::Code | LineKind::Fence) {
            return (Default::default(), Some(l.kind), l.kind == LineKind::Code);
        }
        let content = &raw[cs..];
        (markdown::flags_at(content, off), Some(l.kind), markdown::code_at(content, off))
    }

    // ------------------------------------------------------------ input

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        let hit = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&sc(m, k)));
        if hit(cmd | Modifiers::SHIFT, Key::S) {
            self.save(ctx, true);
        }
        if hit(cmd, Key::S) {
            self.save(ctx, false);
        }
        if hit(cmd, Key::O) {
            self.request(ctx, Pending::Open(None));
        }
        if hit(cmd, Key::N) {
            self.request(ctx, Pending::New);
        }
        if hit(cmd, Key::P) {
            self.export_pdf(ctx, None);
        }
        if hit(cmd, Key::B) {
            self.bold(ctx);
        }
        if hit(cmd, Key::I) {
            self.italic(ctx);
        }
        if hit(cmd, Key::K) {
            self.open_link_dialog(ctx);
        }
        if hit(cmd | Modifiers::SHIFT, Key::X) {
            self.strike(ctx);
        }
        if hit(cmd, Key::E) {
            self.code(ctx);
        }
        for (k, n) in [(Key::Num1, 1), (Key::Num2, 2), (Key::Num3, 3), (Key::Num4, 4)] {
            if hit(cmd, k) {
                self.block(ctx, Block::Heading(n));
            }
        }
        if hit(cmd, Key::Num0) {
            self.block(ctx, Block::Paragraph);
        }
        if hit(cmd | Modifiers::SHIFT, Key::Num8) {
            self.block(ctx, Block::Bullet);
        }
        if hit(cmd | Modifiers::SHIFT, Key::Num7) {
            self.block(ctx, Block::Numbered);
        }
        if hit(cmd, Key::Slash) {
            self.mode = match self.mode {
                Mode::Live => Mode::Source,
                Mode::Source => Mode::Reading,
                Mode::Reading => Mode::Live,
            };
        }

        // Keys that behave like a word processor.
        let id = Self::editor_id();
        if self.mode == Mode::Reading || !ctx.memory(|m| m.has_focus(id)) {
            return;
        }
        let sel = self.selection(ctx);
        if sel.0 != sel.1 {
            return;
        }
        let c = sel.0;
        let pressed = |k: Key, m: Modifiers| ctx.input(|i| i.key_pressed(k) && i.modifiers.matches_exact(m));
        let mut t = self.text.clone();
        let mut done: Option<(Change, Key, Modifiers)> = None;
        if pressed(Key::Enter, Modifiers::NONE) {
            let r = edit::table_enter(&mut t, c)
                .or_else(|| edit::block_start_enter(&mut t, c))
                .or_else(|| edit::list_enter(&mut t, c));
            done = r.map(|ch| (ch, Key::Enter, Modifiers::NONE));
        } else if pressed(Key::Tab, Modifiers::NONE) {
            let r = edit::table_tab(&mut t, c, false).or_else(|| edit::indent_line(&mut t, c, false));
            done = r.map(|ch| (ch, Key::Tab, Modifiers::NONE));
        } else if pressed(Key::Tab, Modifiers::SHIFT) {
            let r = edit::table_tab(&mut t, c, true).or_else(|| edit::indent_line(&mut t, c, true));
            done = r.map(|ch| (ch, Key::Tab, Modifiers::SHIFT));
        } else if self.mode == Mode::Live && pressed(Key::Backspace, Modifiers::NONE) {
            done = edit::smart_backspace(&mut t, c, &self.mask).map(|ch| (ch, Key::Backspace, Modifiers::NONE));
        } else if self.mode == Mode::Live && pressed(Key::Delete, Modifiers::NONE) {
            done = edit::smart_delete(&mut t, c, &self.mask).map(|ch| (ch, Key::Delete, Modifiers::NONE));
        }
        if let Some((ch, key, m)) = done {
            ctx.input_mut(|i| i.consume_key(m, key));
            self.text = t;
            self.set_cursor(ctx, ch.sel);
        }
    }

    /// After the editor moved the cursor: step over hidden symbols so every
    /// arrow press moves visibly, and never leave the cursor inside one.
    fn fix_cursor(&self, ctx: &egui::Context, prev: usize, text_changed: bool) {
        let id = Self::editor_id();
        let Some(mut state) = egui::TextEdit::load_state(ctx, id) else { return };
        let Some(range) = state.cursor.char_range() else { return };
        let mask = &self.mask;
        let len = self.text.chars().count();
        if mask.len() != len {
            return;
        }
        let c = range.primary.index.0.min(len);
        let (right, left, shift) = ctx.input(|i| {
            let plain = i.modifiers.matches_logically(Modifiers::NONE) || i.modifiers.matches_logically(Modifiers::SHIFT);
            (
                plain && i.key_pressed(Key::ArrowRight),
                plain && i.key_pressed(Key::ArrowLeft),
                i.modifiers.shift,
            )
        });
        let mut n = c;
        if !text_changed && c.abs_diff(prev) == 1 && (right || left) {
            n = prev;
            if right && c > prev {
                while n < len {
                    let h = mask[n];
                    n += 1;
                    if !h {
                        break;
                    }
                }
            } else if left && c < prev {
                while n > 0 {
                    let h = mask[n - 1];
                    n -= 1;
                    if !h {
                        break;
                    }
                }
            } else {
                n = c;
            }
        }
        // Never sit in front of a hidden heading / list symbol at the start of a line.
        let chars: Vec<char> = self.text.chars().collect();
        if n < len && mask[n] {
            let mut ls = n;
            while ls > 0 && chars[ls - 1] != '\n' {
                ls -= 1;
            }
            if (ls..n).all(|i| mask[i] || chars[i] == ' ') {
                while n < len && mask[n] {
                    n += 1;
                }
            }
        }
        // Not between two hidden symbols.
        if n > 0 && n < len && mask[n - 1] && mask[n] && chars[n] != '\n' {
            if left && n < prev {
                while n > 0 && mask[n - 1] {
                    n -= 1;
                }
            } else {
                while n < len && mask[n] {
                    n += 1;
                }
            }
        }
        if n != c {
            let secondary = if shift { range.secondary } else { CCursor::new(n) };
            state.cursor.set_char_range(Some(CCursorRange::two(secondary, CCursor::new(n))));
            egui::TextEdit::store_state(ctx, id, state);
        }
    }

    fn apply_visuals(&mut self, ctx: &egui::Context) {
        if self.applied_dark == Some(self.dark) {
            return;
        }
        self.applied_dark = Some(self.dark);
        let p = self.palette();
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.selection.bg_fill = p.selection;
        v.selection.stroke = Stroke::new(1.0, p.accent);
        v.text_cursor.stroke = Stroke::new(2.0, p.accent);
        v.panel_fill = if self.dark { Color32::from_rgb(0x1C, 0x1F, 0x25) } else { Color32::from_rgb(0xF8, 0xF9, 0xFB) };
        v.hyperlink_color = p.link;
        ctx.set_visuals(v);
        ctx.global_style_mut(|s| {
            s.spacing.button_padding = Vec2::new(7.0, 3.0);
            s.spacing.item_spacing = Vec2::new(6.0, 6.0);
        });
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let t = format!("{}{} — Markdown Writer", if self.dirty() { "● " } else { "" }, self.doc_name());
        if t != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(t.clone()));
            self.title = t;
        }
    }

    fn screenshot_tick(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if shot.done.load(Ordering::SeqCst) {
            self.allow_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if shot.frames >= 120 && !shot.requested {
            shot.requested = true;
            let path = shot.path.clone();
            let done = shot.done.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.size;
                let mut bytes = Vec::with_capacity(w * h * 4);
                for c in &img.pixels {
                    bytes.extend_from_slice(&c.to_srgba_unmultiplied());
                }
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = image::save_buffer(&path, &bytes, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
                    eprintln!("could not save screenshot: {e}");
                }
                done.store(true, Ordering::SeqCst);
            });
        }
        if shot.frames > 1500 {
            eprintln!("screenshot timed out");
            std::process::exit(1);
        }
    }

    // ------------------------------------------------------------ panels

    fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New").clicked() {
                    self.request(&ctx, Pending::New);
                }
                if ui.button("Open…").clicked() {
                    self.request(&ctx, Pending::Open(None));
                }
                ui.menu_button("Open Recent", |ui| {
                    if self.recent.is_empty() {
                        ui.label(RichText::new("No recent documents").italics());
                    }
                    let mut chosen = None;
                    for (i, p) in self.recent.iter().enumerate() {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let folder = p
                            .parent()
                            .and_then(|d| d.file_name())
                            .map(|n| format!("  — {}", n.to_string_lossy()))
                            .unwrap_or_default();
                        let label = if i < 9 { format!("{}  {name}{folder}", i + 1) } else { format!("    {name}{folder}") };
                        if ui.button(label).on_hover_text(p.to_string_lossy()).clicked() {
                            chosen = Some(p.clone());
                        }
                    }
                    if !self.recent.is_empty() {
                        ui.separator();
                        if ui.button("Clear list").clicked() {
                            recent::clear(&mut self.recent);
                        }
                    }
                    if let Some(p) = chosen {
                        self.request(&ctx, Pending::Open(Some(p)));
                    }
                });
                ui.separator();
                if ui.button("Save").clicked() {
                    self.save(&ctx, false);
                }
                if ui.button("Save As…").clicked() {
                    self.save(&ctx, true);
                }
                ui.separator();
                if ui.button("Export as PDF…").clicked() {
                    self.export_pdf(&ctx, None);
                }
                if ui.button("Export as Web Page…").clicked() {
                    self.export_html(&ctx);
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    self.request(&ctx, Pending::Quit);
                }
            });
            ui.menu_button("Format", |ui| {
                if ui.button("Bold").clicked() {
                    self.bold(&ctx);
                }
                if ui.button("Italic").clicked() {
                    self.italic(&ctx);
                }
                if ui.button("Strikethrough").clicked() {
                    self.strike(&ctx);
                }
                if ui.button("Inline code").clicked() {
                    self.code(&ctx);
                }
                if ui.button("Link…").clicked() {
                    self.open_link_dialog(&ctx);
                }
                ui.separator();
                for n in 1..=4u8 {
                    if ui.button(format!("Heading {n}")).clicked() {
                        self.block(&ctx, Block::Heading(n));
                    }
                }
                if ui.button("Normal text").clicked() {
                    self.block(&ctx, Block::Paragraph);
                }
                ui.separator();
                if ui.button("Bulleted list").clicked() {
                    self.block(&ctx, Block::Bullet);
                }
                if ui.button("Numbered list").clicked() {
                    self.block(&ctx, Block::Numbered);
                }
                if ui.button("To-do list").clicked() {
                    self.block(&ctx, Block::Task);
                }
                if ui.button("Quote").clicked() {
                    self.block(&ctx, Block::Quote);
                }
            });
            ui.menu_button("Insert", |ui| {
                if ui.button("Picture…").clicked() {
                    self.insert_picture(&ctx);
                }
                if ui.button("Table").clicked() {
                    self.insert_table(&ctx);
                }
                if ui.button("Table: add row").clicked() {
                    self.add_row(&ctx);
                }
                if ui.button("Table: add column").clicked() {
                    self.add_column(&ctx);
                }
                ui.separator();
                if ui.button("Code block").clicked() {
                    self.insert(&ctx, "```\n\n```", 4);
                }
                if ui.button("Divider line").clicked() {
                    self.insert(&ctx, "---\n", 4);
                }
            });
            ui.menu_button("View", |ui| {
                ui.radio_value(&mut self.mode, Mode::Live, "Visual (what you see is what you get)");
                ui.radio_value(&mut self.mode, Mode::Source, "Markdown source");
                ui.radio_value(&mut self.mode, Mode::Reading, "Reading");
                ui.separator();
                ui.checkbox(&mut self.show_outline, "Show outline");
                ui.checkbox(&mut self.dark, "Dark theme");
                ui.separator();
                ui.radio_value(&mut self.face, Face::Serif, "Serif font");
                ui.radio_value(&mut self.face, Face::Sans, "Sans-serif font");
                ui.horizontal(|ui| {
                    ui.label("Text size");
                    ui.add(egui::Slider::new(&mut self.size, 12.0..=26.0).step_by(1.0));
                });
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette();
        let (flags, kind, in_code) = if self.mode == Mode::Reading { (Default::default(), None, false) } else { self.current_format(&ctx) };
        ui.horizontal(|ui| {
            let btn = |ui: &mut egui::Ui, label: RichText, tip: &str, on: bool| -> bool {
                ui.add(egui::Button::new(label).selected(on).min_size(Vec2::new(30.0, 26.0)))
                    .on_hover_text(tip)
                    .clicked()
            };
            for (n, label) in [(1u8, "H1"), (2, "H2"), (3, "H3")] {
                if btn(ui, RichText::new(label).strong(), &format!("Heading {n}  (Ctrl/⌘ {n})"), kind == Some(LineKind::Heading(n))) {
                    self.block(&ctx, Block::Heading(n));
                }
            }
            if btn(ui, RichText::new("¶"), "Normal text  (Ctrl/⌘ 0)", kind == Some(LineKind::Paragraph)) {
                self.block(&ctx, Block::Paragraph);
            }
            ui.separator();
            if btn(ui, RichText::new("B").strong().size(15.0), "Bold  (Ctrl/⌘ B)", flags.bold) {
                self.bold(&ctx);
            }
            if btn(ui, RichText::new("I").italics().size(15.0), "Italic  (Ctrl/⌘ I)", flags.italic) {
                self.italic(&ctx);
            }
            if btn(ui, RichText::new("S").strikethrough().size(15.0), "Strikethrough  (Ctrl/⌘ Shift X)", flags.strike) {
                self.strike(&ctx);
            }
            if btn(ui, RichText::new("</>").monospace(), "Inline code  (Ctrl/⌘ E)", in_code) {
                self.code(&ctx);
            }
            if btn(ui, RichText::new("🔗"), "Add or edit link  (Ctrl/⌘ K)", flags.link) {
                self.open_link_dialog(&ctx);
            }
            ui.separator();
            if btn(ui, RichText::new("• List"), "Bulleted list  (Tab nests)", kind == Some(LineKind::Bullet)) {
                self.block(&ctx, Block::Bullet);
            }
            if btn(ui, RichText::new("1. List"), "Numbered list", kind == Some(LineKind::Ordered)) {
                self.block(&ctx, Block::Numbered);
            }
            if btn(ui, RichText::new("☑ To-do"), "To-do list", matches!(kind, Some(LineKind::Task(_)))) {
                self.block(&ctx, Block::Task);
            }
            if btn(ui, RichText::new("“ Quote"), "Quote", kind == Some(LineKind::Quote)) {
                self.block(&ctx, Block::Quote);
            }
            ui.separator();
            if btn(ui, RichText::new("▦ Table"), "Insert a table (Tab moves between cells, Enter adds a row)", kind == Some(LineKind::Table)) {
                self.insert_table(&ctx);
            }
            if btn(ui, RichText::new("🖼 Picture"), "Insert a picture", false) {
                self.insert_picture(&ctx);
            }
            if btn(ui, RichText::new("{ }").monospace(), "Code block", matches!(kind, Some(LineKind::Code))) {
                self.insert(&ctx, "```\n\n```", 4);
            }
            if btn(ui, RichText::new("―"), "Divider line", false) {
                self.insert(&ctx, "---\n", 4);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dark_label = if self.dark { "☀" } else { "🌙" };
                if ui.add(egui::Button::new(dark_label).min_size(Vec2::new(30.0, 26.0))).on_hover_text("Light / dark theme").clicked() {
                    self.dark = !self.dark;
                }
                if ui
                    .add(egui::Button::new("⬇ PDF").min_size(Vec2::new(30.0, 26.0)))
                    .on_hover_text("Export as PDF  (Ctrl/⌘ P)")
                    .clicked()
                {
                    self.export_pdf(&ctx, None);
                }
                ui.add_space(6.0);
                Frame::new()
                    .fill(if self.dark { Color32::from_rgb(0x2A, 0x2E, 0x37) } else { Color32::from_rgb(0xE8, 0xEB, 0xF0) })
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::same(2))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (m, label, tip) in [
                            (Mode::Reading, "Reading", "Finished page, no editing"),
                            (Mode::Source, "Markdown", "Every Markdown symbol visible and editable"),
                            (Mode::Live, "Visual", "What you see is what you get"),
                        ] {
                            let on = self.mode == m;
                            let text = if on { RichText::new(label).color(Color32::WHITE).strong() } else { RichText::new(label) };
                            let b = egui::Button::new(text)
                                .fill(if on { p.accent } else { Color32::TRANSPARENT })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(5))
                                .min_size(Vec2::new(70.0, 22.0));
                            if ui.add(b).on_hover_text(tip).clicked() {
                                self.mode = m;
                            }
                        }
                    });
            });
        });
    }

    fn outline(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette();
        ui.add_space(10.0);
        ui.label(RichText::new("OUTLINE").size(11.0).color(p.muted).strong());
        ui.add_space(4.0);
        let heads = markdown::outline(&self.text);
        let cursor = self.selection(&ctx).1;
        let current = heads.iter().rposition(|h| h.2 <= cursor);
        egui::ScrollArea::vertical().id_salt("outline").auto_shrink([false, false]).show(ui, |ui| {
            if heads.is_empty() {
                ui.label(RichText::new("Headings you write will appear here.").color(p.muted).italics());
            }
            for (i, (level, title, at)) in heads.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_space(((*level as f32) - 1.0) * 12.0);
                    let mut t = RichText::new(title.as_str()).size(if *level == 1 { 14.0 } else { 13.0 });
                    t = if Some(i) == current { t.color(p.accent).strong() } else { t.color(p.text) };
                    if *level == 1 {
                        t = t.strong();
                    }
                    let r = ui.add(egui::Button::new(t).frame(false).truncate());
                    if r.clicked() {
                        if self.mode != Mode::Reading {
                            self.set_cursor(&ctx, (*at, *at));
                        }
                        self.scroll_to = Some(*at);
                    }
                });
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let p = self.palette();
        let st = markdown::stats(&self.text);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let small = |s: String| RichText::new(s).size(12.0).color(p.muted);
            let state = if self.dirty() { "Edited" } else { "Saved" };
            ui.label(RichText::new(self.doc_name()).size(12.0).color(p.text).strong());
            ui.label(small(state.to_string()));
            let now = ctx.input(|i| i.time);
            if let Some((m, until)) = &self.message {
                if now < *until {
                    ui.label(RichText::new(m.as_str()).size(12.0).color(p.accent));
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mode = match self.mode {
                    Mode::Live => "Visual",
                    Mode::Source => "Markdown source",
                    Mode::Reading => "Reading",
                };
                ui.label(small(mode.to_string()));
                let mins = ((st.words as f32) / 230.0).ceil().max(1.0) as usize;
                ui.label(small(format!("{mins} min read")));
                ui.label(small(format!("{} characters", st.chars)));
                ui.label(small(format!("{} words", st.words)));
            });
        });
    }

    fn page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let id = Self::editor_id();
        let look = self.look();
        let p = look.palette;
        let mode = self.mode;
        self.ensure_pictures(&ctx);
        let sizes = self.picture_sizes();
        let prev_cursor = self.selection(&ctx).1;
        let text_before = self.text.len();

        let viewport_h = ui.available_height();
        let mut area = egui::ScrollArea::vertical().id_salt("page-scroll").auto_shrink([false, false]);
        if std::mem::take(&mut self.scroll_top) {
            area = area.vertical_scroll_offset(0.0);
        }
        area.show(ui, |ui| {
                let avail = ui.available_width();
                let page_w = (avail - 64.0).clamp(320.0, 860.0);
                let side = ((avail - page_w) / 2.0).max(0.0);
                let pad_x: i8 = if page_w > 600.0 { 64 } else { 28 };
                let content_w = page_w - 2.0 * pad_x as f32;
                ui.add_space(24.0);
                ui.horizontal(|ui| {
                    ui.add_space(side);
                    Frame::new()
                        .fill(p.page_bg)
                        .stroke(Stroke::new(1.0, p.page_border))
                        .corner_radius(CornerRadius::same(10))
                        .shadow(Shadow {
                            offset: [0, 4],
                            blur: 18,
                            spread: 0,
                            color: Color32::from_black_alpha(if p.dark { 60 } else { 18 }),
                        })
                        .inner_margin(Margin {
                            left: pad_x,
                            right: pad_x,
                            top: 52,
                            bottom: 72,
                        })
                        .show(ui, |ui| {
                            ui.set_width(content_w);
                            ui.set_min_height((viewport_h - 48.0 - 124.0).max(200.0));
                            let back_slot = ui.painter().add(Shape::Noop);
                            let measure = |job: LayoutJob| ctx.fonts_mut(|f| f.layout_job(job)).size().x;
                            let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                                let env = Env {
                                    measure: &measure,
                                    images: &sizes,
                                };
                                let job = style::layout(buf.as_str(), &look, mode, wrap, &env);
                                ui.ctx().fonts_mut(|f| f.layout_job(job))
                            };
                            let hint = RichText::new("Start writing…").color(p.muted).size(look.size);
                            let output = TextEdit::multiline(&mut self.text)
                                .id(id)
                                .frame(Frame::NONE)
                                .hint_text(hint)
                                .desired_width(content_w)
                                .desired_rows(24)
                                .lock_focus(true)
                                .interactive(mode != Mode::Reading)
                                .layouter(&mut layouter)
                                .show(ui);

                            self.mask = if mode == Mode::Live { style::hidden_mask(&output.galley.job) } else { Vec::new() };

                            let lines = markdown::lines(&self.text);
                            let decos = style::decorations(
                                &self.text,
                                &lines,
                                &output.galley,
                                output.galley_pos,
                                content_w,
                                &look,
                                mode,
                                &sizes,
                            );
                            let to_shape = |d: &Deco| -> Shape {
                                match d {
                                    Deco::Rect { rect, radius, fill } => Shape::rect_filled(*rect, CornerRadius::same(*radius as u8), *fill),
                                    Deco::RectStroke { rect, radius, width, color } => Shape::rect_stroke(
                                        *rect,
                                        CornerRadius::same(*radius as u8),
                                        Stroke::new(*width, *color),
                                        egui::StrokeKind::Inside,
                                    ),
                                    Deco::Line { points, width, color } => Shape::line(points.clone(), Stroke::new(*width, *color)),
                                    Deco::Circle { center, radius, fill, stroke } => {
                                        let mut v = Vec::new();
                                        if let Some(f) = fill {
                                            v.push(Shape::circle_filled(*center, *radius, *f));
                                        }
                                        if let Some((w, c)) = stroke {
                                            v.push(Shape::circle_stroke(*center, *radius, Stroke::new(*w, *c)));
                                        }
                                        Shape::Vec(v)
                                    }
                                    Deco::Image { rect, url } => match self.pictures.get(url) {
                                        Some(Picture::Loaded { tex, .. }) => Shape::image(
                                            tex.id(),
                                            *rect,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        ),
                                        _ => Shape::Noop,
                                    },
                                }
                            };
                            ui.painter().set(back_slot, Shape::Vec(decos.back.iter().map(to_shape).collect()));
                            for d in &decos.front {
                                ui.painter().add(to_shape(d));
                            }

                            // Tick a to-do box when it is clicked.
                            let (click, command) =
                                ctx.input(|i| (if i.pointer.primary_clicked() { i.pointer.interact_pos() } else { None }, i.modifiers.command));
                            if let Some(pos) = click {
                                if let Some(h) = decos.hits.iter().find(|h| h.rect.contains(pos)) {
                                    edit::toggle_task(&mut self.text, lines[h.line].start_char);
                                } else if (command || mode == Mode::Reading) && output.galley_pos.y <= pos.y {
                                    // Ctrl/⌘-click (or any click while reading) opens a link.
                                    let ci = output.galley.cursor_from_pos(pos - output.galley_pos).index.0;
                                    let b = edit::byte_at(&self.text, ci);
                                    if let Some((_, _, _, url)) = markdown::link_at(&self.text, b) {
                                        ctx.open_url(egui::OpenUrl::new_tab(url));
                                    }
                                }
                            }

                            if let Some(ci) = self.scroll_to.take() {
                                let r = output
                                    .galley
                                    .pos_from_cursor(CCursor::new(ci))
                                    .translate(output.galley_pos.to_vec2());
                                ui.scroll_to_rect(r.expand2(Vec2::new(0.0, 24.0)), Some(Align::Min));
                            }
                        });
                });
                ui.add_space(24.0);
            });

        if mode == Mode::Live && ctx.memory(|m| m.has_focus(id)) {
            let changed = self.text.len() != text_before;
            if changed {
                let c = self.selection(&ctx).1;
                if let Some(n) = edit::cleanup_empty(&mut self.text, c) {
                    self.set_cursor(&ctx, (n, n));
                    self.mask.clear();
                }
            }
            self.fix_cursor(&ctx, prev_cursor, changed);
        }
    }

    fn pending_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else { return };
        let name = self.doc_name();
        let mut choice = None;
        egui::Modal::new(Id::unique("save-changes")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(format!("Save changes to “{name}”?"));
            ui.add_space(4.0);
            ui.label("Your changes will be lost if you don't save them.");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(0);
                }
                if ui.button("Don't Save").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                if self.save(ctx, false) {
                    self.run(ctx, action);
                }
            }
            Some(1) => {
                self.pending = None;
                self.saved_text = self.text.clone();
                self.run(ctx, action);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }
}

impl eframe::App for EditorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.screenshot_tick(&ctx);
        self.apply_visuals(&ctx);

        if let Some(out) = self.export_pdf.take() {
            self.export_pdf(&ctx, Some(out));
            self.allow_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }

        if self.first_frame {
            self.first_frame = false;
            let end = self.text.chars().count();
            if self.shot.is_none() {
                self.set_cursor(&ctx, (end, end));
            }
        }

        // Closing with unsaved changes asks first.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty() && self.shot.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }

        // Files dropped on the window open.
        let dropped: Option<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().find_map(|f| {
                let p = f.path();
                (!p.as_os_str().is_empty()).then(|| p.to_path_buf())
            })
        });
        if let Some(p) = dropped {
            self.request(&ctx, Pending::Open(Some(p)));
        }

        if self.pending.is_none() && self.link.is_none() {
            self.shortcuts(&ctx);
        }
        self.update_title(&ctx);

        let p = self.palette();
        let bar_fill = ctx.global_style().visuals.panel_fill;
        egui::Panel::top("top")
            .frame(Frame::new().fill(bar_fill).inner_margin(Margin::symmetric(10, 6)).stroke(Stroke::new(1.0, p.page_border)))
            .show(ui, |ui| {
                self.menu_bar(ui);
                ui.add_space(2.0);
                self.toolbar(ui);
            });
        egui::Panel::bottom("status")
            .frame(Frame::new().fill(bar_fill).inner_margin(Margin::symmetric(12, 5)).stroke(Stroke::new(1.0, p.page_border)))
            .show(ui, |ui| self.status_bar(ui));
        if self.show_outline {
            egui::Panel::left("outline")
                .default_size(220.0)
                .min_size(140.0)
                .frame(Frame::new().fill(bar_fill).inner_margin(Margin::symmetric(14, 6)).stroke(Stroke::new(1.0, p.page_border)))
                .show(ui, |ui| self.outline(ui));
        }
        egui::CentralPanel::no_frame()
            .frame(Frame::new().fill(p.window_bg))
            .show(ui, |ui| self.page(ui));

        self.pending_dialog(&ctx);
        self.link_dialog(&ctx);
    }
}
