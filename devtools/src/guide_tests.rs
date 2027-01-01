//! Keep the English entry points and their Japanese editions in sync.
use crate::root;
use anyhow::{Context, Result};
use regex::Regex;
use std::{collections::BTreeMap, fs, path::Path};

fn text(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| path.display().to_string())
}

#[test]
fn language_links() -> Result<()> {
    let guide = root().join("docs/guide");
    let mut pages = vec![
        root().join("README.md"),
        root().join("devtools/README.md"),
        root().join("devtools/windows_recovery/README.md"),
        root().join("docs/development/build.md"),
        root().join("docs/development/release-validation.md"),
    ];
    for entry in walkdir::WalkDir::new(root().join("docs")) {
        let entry = entry?;
        let path = entry.path();
        if entry.file_name() == "README.md"
            || (path.parent() == Some(guide.as_path())
                && path.extension().is_some_and(|s| s == "md")
                && !entry.file_name().to_string_lossy().ends_with("-ja.md"))
        {
            pages.push(path.to_owned());
        }
    }
    pages.sort();
    pages.dedup();
    for page in pages {
        let stem = page.file_stem().unwrap().to_string_lossy();
        let ja = format!("{stem}-ja.md");
        assert!(
            text(&page)?.contains(&format!("[日本語](./{ja})")),
            "{}",
            page.display()
        );
        let alt = page.with_file_name(&ja);
        assert!(
            text(&alt)?.contains(&format!("[English](./{stem}.md)")),
            "{}",
            alt.display()
        );
    }
    Ok(())
}

// Count each command and its ordered flags. Sample paths, prose and comments
// may differ, and repeated examples must match their counterparts.
fn examples(page: &str) -> BTreeMap<(&str, Vec<&str>), usize> {
    let flags = Regex::new(r"--[a-z-]+").unwrap();
    let mut examples = BTreeMap::new();
    for line in page.lines().filter(|s| s.starts_with("kakikake ")) {
        let mut words = line.split_whitespace().skip(1);
        let command = match words.next() {
            Some("--vault") => words.nth(1),
            first => first,
        }
        .expect("CLI example without a command");
        let args = line.split_once('#').map_or(line, |(args, _)| args);
        let options = flags.find_iter(args).map(|m| m.as_str()).collect();
        *examples.entry((command, options)).or_insert(0) += 1;
    }
    examples
}

#[test]
fn guide_commands_and_options_match() -> Result<()> {
    let guide = root().join("docs/guide");
    for entry in fs::read_dir(&guide)? {
        let ja = entry?.path();
        let Some(stem) = ja
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_suffix("-ja.md"))
        else {
            continue;
        };
        let en = guide.join(format!("{stem}.md"));
        assert_eq!(examples(&text(&en)?), examples(&text(&ja)?), "{stem}");
    }
    Ok(())
}
