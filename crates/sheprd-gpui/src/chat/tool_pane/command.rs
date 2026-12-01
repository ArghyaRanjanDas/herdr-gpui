//! A shell command as the tool pane names it: the program it runs, so calls
//! that all go through one shell tool still group by what they did, and the
//! folder a leading `cd DIR &&` moves into, which reads as a hint rather than
//! as the start of every row. Titles are agent data and only read, never run.
//! Anything this cannot read with confidence names no program, and the call
//! groups under its kind instead.

/// Words that run the program after them, as in `sudo make` or `env X=1
/// cargo`, with their options that take a value as the next word.
const WRAPPERS: &[(&str, &[&str])] = &[
    ("command", &[]),
    ("env", &["-u", "-C", "--unset", "--chdir"]),
    ("exec", &["-a"]),
    ("nohup", &[]),
    (
        "sudo",
        &[
            "-u",
            "-g",
            "-h",
            "-p",
            "-C",
            "-D",
            "-r",
            "-t",
            "-U",
            "-T",
            "--user",
            "--group",
            "--host",
            "--prompt",
            "--close-from",
            "--chdir",
            "--role",
            "--type",
            "--other-user",
            "--command-timeout",
        ],
    ),
    ("time", &["-f", "-o", "--format", "--output"]),
];

/// Wrapper options whose value is itself a command line, which this does
/// not read into.
const COMMAND_OPTIONS: &[&str] = &["-S", "--split-string"];

/// The longest program name a group takes; longer words are not a name.
const PROGRAM_MAX: usize = 32;

/// Shell keywords that start a compound command rather than name a program.
const SHELL_WORDS: &[&str] = &["case", "for", "function", "if", "select", "until", "while"];

/// `title` without the backticks or `$ ` prompt agents put around a command.
/// A title such as ``"`cargo test` (+2 more lines)"`` keeps only what is
/// between its backticks.
fn bare(title: &str) -> &str {
    let title = title.trim();
    let title = match title.strip_prefix('`') {
        Some(rest) => rest.rfind('`').map_or(rest, |end| &rest[..end]),
        None => title,
    }
    .trim();
    title.strip_prefix("$ ").unwrap_or(title).trim_start()
}

/// The next shell word of `line` as written, quotes included, and the rest
/// after it. Quotes and backslashes keep spaces inside one word; a control
/// operator such as `;` or `&&` ends it. `None` once nothing is left, or
/// when a quote is never closed.
fn shell_word(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    let mut quote = None;
    let mut escaped = false;
    for (at, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match quote {
            Some(open) if c == open => quote = None,
            Some('"') if c == '\\' => escaped = true,
            Some(_) => {}
            None => match c {
                '\'' | '"' => quote = Some(c),
                '\\' => escaped = true,
                c if c.is_whitespace() || matches!(c, ';' | '&' | '|') => {
                    return (at > 0).then(|| (&line[..at], &line[at..]));
                }
                _ => {}
            },
        }
    }
    (quote.is_none() && !line.is_empty()).then_some((line, ""))
}

/// The folder `command` moves into first, as its last path component, and
/// what it runs there. A command that does not start with `cd DIR` and
/// `&&` or `;` is returned whole with no folder.
pub(crate) fn split_cd(title: &str) -> (Option<&str>, &str) {
    let command = bare(title);
    let Some(after_cd) = command.strip_prefix("cd ") else {
        return (None, command);
    };
    let Some((dir, rest)) = shell_word(after_cd) else {
        return (None, command);
    };
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix("&&").or_else(|| rest.strip_prefix(';')) else {
        return (None, command);
    };
    let rest = rest.trim_start();
    let dir = dir
        .strip_prefix(['"', '\''])
        .and_then(|dir| dir.strip_suffix(['"', '\'']))
        .unwrap_or(dir);
    let folder = dir.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    if rest.is_empty() || folder.is_empty() {
        return (None, command);
    }
    (Some(folder), rest)
}

/// The program `title` runs: its first word past any `cd DIR &&`,
/// `NAME=value` assignments, and wrappers such as `sudo` with their
/// options, without its directory. `None` when that word is shell syntax,
/// such as `for` or `(`, quoted, or otherwise not plainly a program's name.
pub(crate) fn program(title: &str) -> Option<&str> {
    let mut command = bare(title);
    while let (Some(_), rest) = split_cd(command) {
        command = rest;
    }
    let mut takes_value: Option<&[&str]> = None;
    let name = loop {
        let (word, rest) = shell_word(command)?;
        command = rest;
        if let Some(options) = takes_value {
            if word == "--" {
                takes_value = None;
                continue;
            }
            if word.starts_with('-') {
                if COMMAND_OPTIONS.contains(&word) {
                    return None;
                }
                if options.contains(&word) {
                    command = shell_word(command)?.1;
                }
                continue;
            }
        }
        if is_assignment(word) {
            continue;
        }
        if let Some((_, options)) = WRAPPERS.iter().find(|(name, _)| *name == word) {
            takes_value = Some(options);
            continue;
        }
        break word;
    };
    let name = name.rsplit('/').next().unwrap_or(name);
    let is_name = !name.is_empty()
        && name.len() <= PROGRAM_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        && !name.starts_with('-')
        && !SHELL_WORDS.contains(&name);
    is_name.then_some(name)
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests;
