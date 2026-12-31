use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

pub const DATA: &str = "worksets.txt";
const PREFIX: &str = "Rusty worksets 1";
const LIMIT: usize = 1024 * 1024;

pub fn save(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let tmp = path.with_added_extension("pending");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    theme: Theme,
    compact: bool,
}

pub fn appearance(file: &Path, update: Option<Appearance>) -> io::Result<Appearance> {
    use std::io::Read;
    if let Some(next) = update {
        save(file, serde_json::to_vec(&next)?)?;
        return Ok(next);
    }
    let input = match fs::File::open(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Appearance::default()),
        result => result?,
    };
    let mut bytes = Vec::new();
    input.take(1025).read_to_end(&mut bytes)?;
    if bytes.len() > 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Window preferences are too large.",
        ));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

#[derive(Default, Clone, PartialEq, Debug)]
pub struct Set {
    pub pages: Vec<String>,
    pub paths: Vec<PathBuf>,
}
pub type Library = BTreeMap<String, Set>;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid workset data or size. Choose plain text names and up to 64 local paths.",
    )
}

fn plain(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

pub fn local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        && path
            .to_str()
            .is_some_and(|s| plain(s, 4096) && !s[2..].contains(':'))
}

pub fn decode(data: &str) -> io::Result<Library> {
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

pub fn load(path: &Path) -> io::Result<Library> {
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

pub fn write(path: &Path, old: &Library, next: &Library) -> io::Result<()> {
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

pub fn guide(source: &str) -> Vec<(String, String)> {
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
