//! Questions and answers belong to normal terminal scrollback. Only the
//! current menu / editable input is transient. No cursor position queries.
use super::*;
use crossterm::{
    cursor::{Hide, MoveUp, Show},
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute, queue,
    style::{Print, Stylize},
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

struct Editor {
    rows: u16,
}

impl Editor {
    fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.rows > 0 {
            queue!(out, Print("\r"), Clear(ClearType::CurrentLine))?;
            for _ in 1..self.rows {
                queue!(out, MoveUp(1), Clear(ClearType::CurrentLine))?;
            }
            self.rows = 0;
        }
        Ok(())
    }

    fn draw(&mut self, choices: &[String], index: usize, input: &str) -> io::Result<()> {
        let (width, height) = terminal::size()?;
        // Reserve a column to avoid implicit wrapping at the right edge.
        let width = usize::from(width.saturating_sub(1).max(1));
        let height = height.saturating_sub(1).max(1);
        let lines = layout(choices, index, input, width, usize::from(height));
        let mut out = io::stdout().lock();
        self.rows = self.rows.min(height);
        self.clear(&mut out)?;
        for (selected, line) in lines {
            if self.rows > 0 {
                queue!(out, Print("\r\n"))?;
            }
            if selected {
                queue!(out, Print(line.cyan().bold()))?;
            } else {
                queue!(out, Print(line))?;
            }
            self.rows += 1;
        }
        out.flush()
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        let mut out = io::stdout().lock();
        let _ = self.clear(&mut out);
        let _ = execute!(out, DisableBracketedPaste, Show);
        let _ = terminal::disable_raw_mode();
    }
}

fn wrap(value: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for part in value.graphemes(true) {
        let size = part.width();
        if used + size > width && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            used = 0;
        }
        if size <= width {
            line.push_str(part);
            used += size;
        }
    }
    lines.push(line);
    lines
}

// If even the current selection cannot fit, retain its marker and the
// distinguishing end of the path or repository name.
fn compact_choice(value: &str, width: usize) -> String {
    if width < 4 {
        return "❯".into();
    }
    let mut remaining = width - 3;
    let mut start = value.len();
    for (pos, part) in value.grapheme_indices(true).rev() {
        if part.width() > remaining {
            break;
        }
        remaining -= part.width();
        start = pos;
    }
    format!("❯ …{}", &value[start..])
}

fn layout(
    choices: &[String],
    index: usize,
    input: &str,
    width: usize,
    height: usize,
) -> Vec<(bool, String)> {
    let editing = choices.is_empty();
    let help = if editing {
        text(
            "Enter 決定   Ctrl+U 入力を消す   Esc 中止",
            "Enter accept   Ctrl+U clear   Esc cancel",
        )
        .to_owned()
    } else {
        format!(
            "{} {}/{}   {}",
            text("選択肢", "Option"),
            index + 1,
            choices.len(),
            text(
                "↑↓ 選択   Enter 決定   Esc 中止",
                "↑↓ select   Enter accept   Esc cancel"
            )
        )
    };
    let help = wrap(&help, width);
    let show_help = help.len() + 2 <= height;
    let available = height - if show_help { help.len() } else { 0 };
    let mut rows = Vec::new();
    if editing {
        rows.extend(
            wrap(&format!("❯ {}▏", safe(input)), width)
                .into_iter()
                .map(|line| (true, line)),
        );
    } else {
        let count = choices.len().min(6).min(available);
        let start = index.saturating_sub(count / 2).min(choices.len() - count);
        for (i, choice) in choices.iter().enumerate().skip(start).take(count) {
            let selected = i == index;
            let mark = if selected { "❯" } else { " " };
            let label = safe(choice);
            let lines = wrap(&format!("{mark} {label}"), width);
            if selected && lines.len() > available {
                rows.clear();
                rows.push((true, compact_choice(&label, width)));
                break;
            }
            if i > index && rows.len() + lines.len() > available {
                break;
            }
            rows.extend(lines.into_iter().map(|line| (selected, line)));
        }
    }
    // Long paths and small terminals keep the input cursor or selection visible.
    rows.drain(..rows.len().saturating_sub(available));
    if show_help {
        rows.extend(help.into_iter().map(|line| (false, line)));
    }
    rows
}

pub(super) fn section(index: u8, title: &str) {
    println!("\n{}", format!("{index}/3  {title}").cyan().bold());
}

fn prompt(title: &str, choices: &[String], input: &mut String) -> Result<usize> {
    let width = usize::from(terminal::size()?.0.saturating_sub(3).max(1));
    println!();
    for (i, part) in title.lines().enumerate() {
        for line in wrap(part, width) {
            if i == 0 {
                println!("{}", line.bold());
            } else {
                println!("  {line}");
            }
        }
    }
    terminal::enable_raw_mode()?;
    let mut editor = Editor { rows: 0 };
    execute!(io::stdout(), EnableBracketedPaste, Hide)?;
    let mut index = 0;
    let editing = choices.is_empty();
    loop {
        editor.draw(choices, index, input)?;
        let key = match event::read()? {
            Event::Paste(value) if editing => {
                input.extend(value.chars().filter(|c| !c.is_control()));
                continue;
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => key,
            _ => continue,
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return Err(Error::Confirm),
            KeyCode::Char('c') if ctrl => return Err(Error::Confirm),
            KeyCode::Enter if !editing || !input.trim().is_empty() => return Ok(index),
            KeyCode::Down if !editing => index = (index + 1) % choices.len(),
            KeyCode::Up if !editing => index = (index + choices.len() - 1) % choices.len(),
            KeyCode::Backspace if editing => {
                if let Some((last, _)) = input.grapheme_indices(true).next_back() {
                    input.truncate(last);
                }
            }
            KeyCode::Char('u') if editing && ctrl => input.clear(),
            KeyCode::Char(c) if editing && !ctrl && !c.is_control() => input.push(c),
            _ => (),
        }
    }
}

pub(super) fn answer(value: &str) {
    println!("{} {}", "✓".green(), safe(value));
}

pub(in super::super) fn choose(title: &str, rows: &[String]) -> Result<usize> {
    if rows.is_empty() {
        return Err(Error::NeedInput);
    }
    let index = prompt(title, rows, &mut String::new())?;
    answer(&rows[index]);
    Ok(index)
}

// Keep unchecked repository URLs (which might include credentials) out of
// the permanent transcript. The caller prints the validated repository.
pub(super) fn read_value(title: &str, default: &str) -> Result<String> {
    let mut value = default.to_owned();
    prompt(title, &[], &mut value)?;
    Ok(value.trim().to_owned())
}

pub(super) fn input(title: &str, default: &str) -> Result<String> {
    let value = read_value(title, default)?;
    answer(&value);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_text_and_combining_characters_stay_together() {
        assert_eq!(wrap("ab日本e\u{301}", 4), ["ab日", "本e\u{301}"]);
    }

    #[test]
    fn long_inputs_and_menus_fit_small_terminals() {
        let choices: Vec<_> = (0..60).map(|i| format!("同期先 {i}")).collect();
        for height in [1, 3, 8, 24] {
            for width in [10, 25, 80] {
                for index in [0, 32, 59] {
                    let rows = layout(&choices, index, "", width, height);
                    assert!(rows.len() <= height);
                    let current = rows
                        .iter()
                        .filter(|(selected, _)| *selected)
                        .map(|(_, line)| line.as_str())
                        .collect::<String>();
                    assert!(
                        current.starts_with('❯') && current.ends_with(&index.to_string()),
                        "{width} x {height}: {current}"
                    );
                    assert!(rows.iter().all(|(_, line)| line.width() <= width));
                }
                let rows = layout(&[], 0, &"日本".repeat(100), width, height);
                assert!(rows.len() <= height);
                assert!(
                    rows.iter()
                        .any(|(selected, line)| *selected && line.ends_with('▏'))
                );
            }
        }
    }
}
