use super::{Palette, bold, card, save, small};
use eframe::egui::*;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

const DATA: &str = "worksets.txt";
const PREFIX: &str = "Rusty worksets 1";
const LIMIT: usize = 1024 * 1024;
const TIP: &str = "Worksets and guide   Ctrl+Alt+J";
const GUIDE: &str = include_str!("..\\..\\README.md");
const INPUTS: bool = false;
const ARGUMENTS: bool = false;

#[derive(Default, Clone, PartialEq, Debug)]
struct Set {
    pages: Vec<String>,
    paths: Vec<PathBuf>,
}
type Library = BTreeMap<String, Set>;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid workset data or size. Choose plain text names and up to 64 local paths.",
    )
}

fn plain(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        && path
            .to_str()
            .is_some_and(|s| plain(s, 4096) && !s[2..].contains(':'))
}

fn decode(data: &str) -> io::Result<Library> {
    let mut rows = data.lines();
    if data.len() > LIMIT || rows.next() != Some(PREFIX) {
        return Err(invalid());
    }
    let mut out = Library::new();
    for row in rows {
        let mut fields = row.split('\t');
        let name = fields.next().ok_or_else(invalid)?;
        if !plain(name, 160) || out.contains_key(name) || out.len() == 24 {
            return Err(invalid());
        }
        let mut item = Set::default();
        for field in fields {
            if let Some(label) = field.strip_prefix("page:")
                && plain(label, 240)
                && item.pages.len() < 24
            {
                item.pages.push(label.to_owned());
            } else if let Some(path) = field.strip_prefix("file:")
                && item.paths.len() < 64
                && local(Path::new(path))
            {
                item.paths.push(PathBuf::from(path));
            } else {
                return Err(invalid());
            }
        }
        if item.pages.is_empty() {
            return Err(invalid());
        }
        out.insert(name.to_owned(), item);
    }
    Ok(out)
}

fn load(path: &Path) -> io::Result<Library> {
    use std::io::Read;
    let mut data = String::new();
    match fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Library::new()),
        Err(e) => return Err(e),
        Ok(file) => {
            file.take((LIMIT + 1) as u64).read_to_string(&mut data)?;
        }
    }
    decode(&data)
}

fn write(path: &Path, old: &Library, next: &Library) -> io::Result<()> {
    let mut text = format!("{PREFIX}\n");
    for (name, set) in next {
        text.push_str(name);
        for label in &set.pages {
            text.push_str("\tpage:");
            text.push_str(label);
        }
        for file in &set.paths {
            text.push_str("\tfile:");
            text.push_str(file.to_str().ok_or_else(invalid)?);
        }
        text.push('\n');
    }
    if decode(&text)? != *next {
        return Err(invalid());
    }
    if load(path)? != *old {
        return Err(io::Error::other(
            "Worksets changed in another window. Reopen the app to reload.",
        ));
    }
    save(path, text.as_bytes())
}

fn page(items: &[(&str, &str)], title: &str) -> Option<usize> {
    items.iter().position(|(_, label)| *label == title)
}

fn matches(text: &str, query: &str) -> bool {
    let haystack = text.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| haystack.contains(word))
}

#[derive(Default, Clone)]
struct Inbox {
    next: Vec<PathBuf>,
    last: Vec<PathBuf>,
    expires: u64,
}

fn inbox() -> Id {
    Id::new("workset-input")
}

pub(super) fn receive(ctx: &Context, mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    if !INPUTS {
        return files;
    }
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<Inbox>(inbox());
        if files.is_empty() && frame <= state.expires {
            files = std::mem::take(&mut state.next);
        } else {
            state.next.clear();
        }
        if !files.is_empty() {
            state.last = if files.len() <= 64 && files.iter().all(|f| local(f)) {
                files.clone()
            } else {
                Vec::new()
            };
        }
    });
    files
}

#[derive(Default)]
pub(super) struct Desk {
    tab: usize,
    open: bool,
    focus: bool,
    query: String,
    library: Library,
    error: Option<String>,
    file: PathBuf,
    name: String,
    draft: Set,
    cursor: usize,
    message: String,
    guide: Vec<(String, String)>,
}

impl Desk {
    pub fn new(dir: &Path, ctx: &Context) -> Self {
        let file = dir.join(DATA);
        let saved = load(&file);
        let mut desk = Self {
            error: saved.as_ref().err().map(ToString::to_string),
            library: saved.unwrap_or_default(),
            file,
            ..Default::default()
        };
        if ARGUMENTS {
            let mut args = std::env::args_os().skip(1);
            if args.next().is_some_and(|arg| arg == "--handoff") {
                let paths = args.take(65).map(PathBuf::from).collect::<Vec<_>>();
                if !paths.is_empty() && paths.len() <= 64 && paths.iter().all(|f| local(f)) {
                    ctx.data_mut(|data| {
                        data.insert_temp(
                            inbox(),
                            Inbox {
                                next: paths,
                                last: vec![],
                                expires: 2,
                            },
                        )
                    });
                } else {
                    desk.message =
                        "Handoff needs 1-64 local paths. Drop the files in this window instead."
                            .into();
                    desk.open = true;
                }
            }
        }
        desk
    }

    pub fn button(&mut self, ui: &mut Ui, t: Palette, compact: bool) {
        if super::nav_row(ui, t, compact, "\u{e8f1}", "Worksets", self.open)
            .on_hover_text(TIP)
            .clicked()
        {
            self.toggle();
        }
    }

    fn toggle(&mut self) {
        self.open = !self.open;
        self.focus = self.open;
        self.query.clear();
        self.message.clear();
    }

    pub fn show(&mut self, ctx: &Context, t: Palette, current: &mut usize, items: &[(&str, &str)]) {
        if items.is_empty() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::CTRL | Modifiers::ALT, Key::J)) {
            self.toggle();
        }
        if !self.open {
            return;
        }
        let screen = ctx.content_rect();
        let modal=Modal::new("worksets".into())
            .frame(card(t).shadow(ctx.style().visuals.popup_shadow))
            .show(ctx,|ui|{
                ui.set_width((screen.width()-94.).clamp(240.,670.));
                ui.horizontal_wrapped(|ui|{
                    ui.label(RichText::new("Worksets").font(bold(21.)));
                    for (id,label) in ["Go to","Build","Saved","Guide"].iter().enumerate() {
                        if ui.selectable_value(&mut self.tab,id,*label).clicked() {
                            self.focus=true;self.query.clear();self.message.clear();
                        }
                    }
                    if ui.button("Close").clicked(){self.open=false;}
                });
                ScrollArea::vertical().max_height((screen.height()-168.).max(110.)).id_salt(("desk",self.tab)).show(ui,|ui|{
                    if let Some(error)=&self.error {
                        ui.colored_label(t.warning,format!("Worksets are read-only. Repair or move worksets.txt and restart: {error}"));
                    }
                    if !self.message.is_empty(){ui.label(&self.message);}
                    match self.tab {
                        0=>self.go(ui,t,current,items),
                        1=>self.edit(ui,t,current,items),
                        2=>self.saved(ui,t),
                        _=>self.help(ui,t),
                    }
                });
            });
        if modal.should_close() {
            self.open = false;
        }
    }

    fn find(&mut self, ui: &mut Ui, hint: &str) -> bool {
        let field = ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text(hint)
                .char_limit(100)
                .desired_width(f32::INFINITY),
        );
        if self.focus {
            field.request_focus();
            self.focus = false;
        }
        field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }

    fn go(&mut self, ui: &mut Ui, t: Palette, current: &mut usize, items: &[(&str, &str)]) {
        let enter = self.find(ui, "Search pages, saved worksets and instructions");
        let mut first = true;
        for (i, &(_, label)) in items.iter().enumerate() {
            if matches(label, &self.query) {
                if ui.selectable_label(i == *current, label).clicked() || first && enter {
                    *current = i;
                    self.open = false;
                    return;
                }
                first = false;
            }
        }
        self.saved(ui, t);
        if !self.query.trim().is_empty() {
            ui.separator();
            self.sections(ui, t);
        }
    }

    fn store(&mut self, next: Library) {
        if self.error.is_some() {
            return;
        }
        match write(&self.file, &self.library, &next) {
            Ok(()) => {
                self.library = next;
                self.message = "Worksets saved on this PC.".into();
            }
            Err(e) => self.message = format!("Not saved: {e}"),
        }
    }

    fn saved(&mut self, ui: &mut Ui, t: Palette) {
        if self.tab == 2 {
            self.find(ui, "Filter saved worksets");
        }
        if self.library.is_empty() {
            ui.label(small(
                t,
                "Use Build to save the sequence of pages you use for a recurring task.",
            ));
            return;
        }
        let mut remove = None;
        for (name, set) in &self.library {
            if !matches(&format!("{} {}", name, set.pages.join(" ")), &self.query) {
                continue;
            }
            ui.push_id(name, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(name)
                        .on_hover_text("Review steps before opening")
                        .clicked()
                    {
                        self.draft = set.clone();
                        self.name = name.clone();
                        self.cursor = 0;
                        self.tab = 1;
                        self.message.clear();
                    }
                    ui.label(small(
                        t,
                        format!("{} steps / {} inputs", set.pages.len(), set.paths.len()),
                    ));
                    ui.menu_button("Remove", |ui| {
                        if ui.button("Remove workset, keep files").clicked() {
                            remove = Some(name.clone());
                            ui.close();
                        }
                    });
                });
                ui.add(Label::new(small(t, set.pages.join("  >  "))).truncate());
            });
        }
        if let Some(name) = remove {
            let mut next = self.library.clone();
            next.remove(&name);
            self.store(next);
        }
    }

    fn edit(&mut self, ui: &mut Ui, t: Palette, current: &mut usize, items: &[(&str, &str)]) {
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.name)
                    .char_limit(40)
                    .hint_text("Name this workset")
                    .desired_width(220.),
            );
            let name = self.name.trim().to_owned();
            let exists = self.library.contains_key(&name);
            let valid = self.error.is_none()
                && !name.is_empty()
                && !self.draft.pages.is_empty()
                && (exists || self.library.len() < 24);
            if ui
                .add_enabled(
                    valid,
                    Button::new(if exists { "Replace saved" } else { "Save" }),
                )
                .clicked()
            {
                let mut next = self.library.clone();
                next.insert(name, self.draft.clone());
                self.store(next);
            }
            if ui
                .button("New")
                .on_hover_text("Clear this draft only")
                .clicked()
            {
                self.name.clear();
                self.draft = Set::default();
                self.message.clear();
                self.cursor = 0;
            }
        });
        ui.label(small(t,"Add pages in order. Open a step to go there. Ctrl+Alt+J brings you back. Page links never run actions."));
        ui.horizontal_wrapped(|ui| {
            for &(_, title) in items {
                if ui
                    .add_enabled(
                        self.draft.pages.len() < 24,
                        Button::new(format!("+ {title}")),
                    )
                    .clicked()
                {
                    self.draft.pages.push(title.into());
                }
            }
        });
        let mut remove = None;
        let count = self.draft.pages.len();
        for i in 0..count {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let name = &self.draft.pages[i];
                    let route = page(items, name);
                    if ui
                        .add_enabled(
                            route.is_some(),
                            Button::selectable(
                                self.cursor == i,
                                format!("{}.  Open {name}", i + 1),
                            ),
                        )
                        .on_disabled_hover_text("Page is unavailable in this view.")
                        .clicked()
                        && let Some(target) = route
                    {
                        *current = target;
                        self.cursor = (i + 1) % count;
                        self.open = false;
                    }
                    if ui.add_enabled(i > 0, Button::new("Up")).clicked() {
                        self.draft.pages.swap(i, i - 1);
                        self.cursor = i - 1;
                    }
                    if ui.add_enabled(i + 1 < count, Button::new("Down")).clicked() {
                        self.draft.pages.swap(i, i + 1);
                        self.cursor = i + 1;
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            self.draft.pages.remove(i);
            self.cursor = self.cursor.min(self.draft.pages.len().saturating_sub(1));
        }
        if INPUTS {
            self.inputs(ui, t);
        }
    }

    fn inputs(&mut self, ui: &mut Ui, t: Palette) {
        ui.separator();
        ui.label(small(t,"Optional: attach the most recent drop (up to 64 local paths). Save writes paths, not file contents, to worksets.txt in plain text."));
        if ui.button("Attach last drop").clicked() {
            let last = ui
                .ctx()
                .data(|data| data.get_temp::<Inbox>(inbox()))
                .unwrap_or_default()
                .last;
            if last.is_empty() {
                self.message = "Drop local files into the app first, then reopen Worksets.".into();
            } else {
                self.draft.paths = last;
                self.message.clear();
            }
        }
        if !self.draft.paths.is_empty() {
            for path in &self.draft.paths {
                let label = path.display().to_string();
                ui.add(Label::new(&label).truncate()).on_hover_text(label);
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Open inputs in this view").clicked() {
                    let expires = ui.ctx().cumulative_frame_nr() + 1;
                    ui.ctx().data_mut(|data| {
                        let state = data.get_temp_mut_or_default::<Inbox>(inbox());
                        state.next = self.draft.paths.clone();
                        state.expires = expires;
                    });
                    self.open = false;
                    ui.ctx().request_repaint();
                }
                if ui.button("Detach inputs").clicked() {
                    self.draft.paths.clear();
                }
            });
        }
    }

    fn help(&mut self, ui: &mut Ui, t: Palette) {
        self.find(ui, "Find instructions and keyboard shortcuts");
        self.sections(ui, t);
    }

    fn sections(&mut self, ui: &mut Ui, t: Palette) {
        if self.guide.is_empty() {
            self.guide = guide(GUIDE);
        }
        let mut found = false;
        for (title, body) in &self.guide {
            if matches(&format!("{title} {body}"), &self.query) {
                found = true;
                ui.collapsing(title, |ui| {
                    if ui.small_button("Copy instructions").clicked() {
                        ui.ctx().copy_text(body.clone());
                    }
                    ui.add(Label::new(body).wrap().selectable(true));
                });
            }
        }
        if !found {
            ui.label(small(t, "No matching guide section. Try one keyword."));
        }
    }
}

fn guide(source: &str) -> Vec<(String, String)> {
    let mut sections = Vec::new();
    let mut title = String::new();
    let mut content = String::new();
    for line in source.lines().chain(["## "]) {
        if let Some(name) = line
            .strip_prefix("## ")
            .or_else(|| line.strip_prefix("### "))
        {
            if !content.trim().is_empty() && !title.is_empty() {
                sections.push((title, content.trim().to_owned()));
            }
            title = name.to_owned();
            content.clear();
        } else if title != "Windows downloads"
            && !line.starts_with("<")
            && !line.starts_with("```")
            && !line.starts_with("| ---")
        {
            let clean = line
                .replace("**", "")
                .replace('`', "")
                .replace("<kbd>", "")
                .replace("</kbd>", "");
            content.push_str(clean.trim_matches('|').trim());
            content.push('\n');
        }
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reordered_pages_reopen_by_label_and_missing_pages_never_fall_through() {
        let saved =
            decode("Rusty worksets 1\nReview\tpage:Source\tpage:Export\tpage:Source\n").unwrap();
        let items = [("", "Details"), ("", "Source")];
        assert_eq!(page(&items, &saved["Review"].pages[0]), Some(1));
        assert_eq!(page(&items, &saved["Review"].pages[1]), None);
        assert_eq!(saved["Review"].pages.len(), 3);
    }

    #[test]
    fn rejects_broken_libraries_and_nonlocal_paths() {
        for bad in [
            "",
            "bad\n",
            "Rusty worksets 1\nEmpty",
            "Rusty worksets 1\nA\tpage:X\nA\tpage:Y",
            "Rusty worksets 1\nA\tpage:X\tfile:..\\file",
            "Rusty worksets 1\nA\tpage:X\tfile:\\\\server\\share\\file",
        ] {
            assert!(decode(bad).is_err());
        }
        assert!(decode("Rusty worksets 1\r\nA\tpage:X\tfile:C:\\Test\\one two.csv\r\n").is_ok());
    }

    #[test]
    fn handbook_search_includes_last_section_and_excludes_downloads() {
        let result = guide(
            "## Windows downloads\nignore\n## Inspect\nSearch **source** columns\n### Save\nExport `CSV`",
        );
        assert_eq!(result.len(), 2);
        assert!(matches(&result[1].1, "csv EXPORT"));
        assert!(!matches(&result[0].1, "source csv"));
    }

    #[test]
    fn queued_paths_are_delivered_once_and_never_merged_with_a_new_user_drop() {
        if !INPUTS {
            return;
        }
        let ctx = Context::default();
        let files = vec![PathBuf::from(r"C:\Samples\a.csv")];
        let queue = || {
            ctx.data_mut(|d| {
                d.insert_temp(
                    inbox(),
                    Inbox {
                        next: files.clone(),
                        expires: 1,
                        ..Default::default()
                    },
                )
            })
        };
        queue();
        assert_eq!(receive(&ctx, vec![]), files);
        assert!(receive(&ctx, vec![]).is_empty());
        queue();
        let direct = vec![PathBuf::from(r"C:\Samples\manual.csv")];
        assert_eq!(receive(&ctx, direct.clone()), direct);
        assert!(receive(&ctx, vec![]).is_empty());
    }
}
