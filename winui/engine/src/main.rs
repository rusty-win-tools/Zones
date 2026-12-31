//! Private JSON-lines transport for the WinUI window. The engine exits on pipe closure.
mod app;
mod store;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, Write},
    path::{Component, PathBuf},
};

fn data_dir() -> Result<PathBuf> {
    let dir =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Local app data is unavailable")?)
            .join("Rusty")
            .join("Zones.WinUI");
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn input_paths(value: &Value) -> Result<Vec<PathBuf>> {
    let items = value.as_array().context("Supply a list of local paths.")?;
    ensure!(items.len() <= 64, "Choose up to 64 files or folders.");
    items
        .iter()
        .map(|item| {
            let raw = item.as_str().context("Expected a local path.")?;
            let path = PathBuf::from(raw);
            ensure!(
                store::local(&path)
                    && raw.as_bytes().get(2) == Some(&b'\\')
                    && !path.components().any(|c| c == Component::ParentDir),
                "Choose full paths on local drives."
            );
            Ok(path)
        })
        .collect()
}

fn dispatch(engine: &mut app::Engine, request: &Value) -> Result<Value> {
    match request["op"].as_str().context("A command is required")? {
        "__ping" => Ok(json!(true)),
        "__guide" => Ok(json!(store::guide(include_str!(r"..\..\..\README.md")))),
        "__appearance" => {
            let file = data_dir()?.join("window-appearance.json");
            let save = serde_json::from_value(request["save"].clone())?;
            Ok(json!(store::appearance(&file, save)?))
        }
        "__check_inputs" => {
            let paths = input_paths(&request["paths"])?;
            ensure!(!paths.is_empty(), "Choose at least one file or folder.");
            for path in paths {
                let metadata = fs::symlink_metadata(&path)
                    .with_context(|| format!("Cannot open {}", path.display()))?;
                ensure!(
                    metadata.is_file() || metadata.is_dir(),
                    "Choose local files or folders, not links."
                );
            }
            Ok(json!(true))
        }
        op @ ("__worksets" | "__save_set" | "__remove_set") => {
            let file = data_dir()?.join(store::DATA);
            let old = store::load(&file)?;
            let mut next = old.clone();
            match op {
                "__save_set" => {
                    let name = request["name"].as_str().context("Name this workset")?;
                    let set = next.entry(name.trim().to_owned()).or_default();
                    set.pages = serde_json::from_value(request["pages"].clone())?;
                    if let Some(paths) = request.get("paths") {
                        set.paths = input_paths(paths)?;
                    }
                }
                "__remove_set" => {
                    next.remove(request["name"].as_str().context("Select a workset")?);
                }
                _ => {}
            }
            if next != old {
                store::write(&file, &old, &next)?;
            }
            Ok(Value::Array(
                next.iter()
                    .map(|(name, set)| {
                        json!({ "name": name, "pages": set.pages, "paths": set.paths })
                    })
                    .collect(),
            ))
        }
        op if op.starts_with("__") => bail!("Unknown window command"),
        _ => engine.handle(request),
    }
}

fn main() -> Result<()> {
    let mut engine: app::Engine = Default::default();
    let mut output = io::BufWriter::new(io::stdout().lock());
    for input in io::stdin().lock().lines() {
        let line = input?;
        let result = serde_json::from_str::<Value>(&line)
            .map_err(anyhow::Error::from)
            .and_then(|request| dispatch(&mut engine, &request));
        let response = match result {
            Ok(data) => json!({ "data": data }),
            Err(error) => json!({ "error": format!("{error:#}") }),
        };
        serde_json::to_writer(&mut output, &response)?;
        writeln!(output)?;
        output.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod input_tests {
    use super::*;

    #[test]
    fn local_input_batches_are_ordered_and_rejected_in_full() {
        let file = r"C:\Local files\a & b.txt";
        let folder = r"D:\Photos";
        assert_eq!(
            input_paths(&json!([file, folder])).unwrap(),
            [PathBuf::from(file), PathBuf::from(folder)]
        );
        for invalid in [
            r"relative",
            r"C:drive-relative",
            r"\\server\share\file",
            r"\\?\C:\device",
            r"C:\file:another",
            r"C:\folder\..\file",
            "C:\\two\nlines",
        ] {
            assert!(input_paths(&json!([file, invalid])).is_err());
        }
        assert!(input_paths(&json!([file, null])).is_err());
        assert!(input_paths(&json!(vec![file; 65])).is_err());
    }
}
