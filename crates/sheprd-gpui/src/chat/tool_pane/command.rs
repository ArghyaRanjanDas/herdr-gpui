//! A shell command as the tool pane names it: the program it runs, so calls
//! that all go through one shell tool still group by what they did, and the
//! folder a leading `cd DIR &&` moves into, which reads as a hint rather than
//! as the start of every row. Titles are agent data and only read, never run.

/// Words that run the program after them, as in `sudo make` or `env X=1 cargo`.
const WRAPPERS: &[&str] = &["command", "env", "exec", "nohup", "sudo", "time"];

/// The longest program name a group takes; longer words are not a name.
const PROGRAM_MAX: usize = 32;

/// `title` without the backticks or `$ ` prompt agents put around a command.
fn bare(title: &str) -> &str {
    let title = title.trim().trim_matches('`').trim();
    title.strip_prefix("$ ").unwrap_or(title).trim_start()
}

/// The folder `command` moves into first, as its last path component, and
/// what it runs there. A command that does not start with `cd DIR` and
/// `&&` or `;` is returned whole with no folder.
pub(crate) fn split_cd(title: &str) -> (Option<&str>, &str) {
    let command = bare(title);
    let Some(rest) = command.strip_prefix("cd ") else {
        return (None, command);
    };
    let rest = rest.trim_start();
    let (dir, rest) = match rest.chars().next() {
        Some(quote @ ('"' | '\'')) => match rest[1..].find(quote) {
            Some(end) => (&rest[1..=end], &rest[end + 2..]),
            None => return (None, command),
        },
        _ => rest.split_at(
            rest.find(|c: char| c.is_whitespace() || matches!(c, ';' | '&'))
                .unwrap_or(rest.len()),
        ),
    };
    let rest = rest.trim_start();
    let Some(rest) = rest.strip_prefix("&&").or_else(|| rest.strip_prefix(';')) else {
        return (None, command);
    };
    let rest = rest.trim_start();
    let folder = dir.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    if rest.is_empty() || folder.is_empty() {
        return (None, command);
    }
    (Some(folder), rest)
}

/// The program `title` runs: its first word past any `cd DIR &&`,
/// `NAME=value` assignments, and wrappers such as `sudo`, without its
/// directory. `None` when that word is shell syntax, such as `for` or `(`,
/// rather than a program's name.
pub(crate) fn program(title: &str) -> Option<&str> {
    let mut command = bare(title);
    while let (Some(_), rest) = split_cd(command) {
        command = rest;
    }
    let mut words = command.split_whitespace();
    let word = loop {
        let word = words.next()?;
        if is_assignment(word) || WRAPPERS.contains(&word) {
            continue;
        }
        break word;
    };
    let name = word.rsplit('/').next().unwrap_or(word);
    let is_name = !name.is_empty()
        && name.len() <= PROGRAM_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        && !SHELL_WORDS.contains(&name);
    is_name.then_some(name)
}

/// Shell keywords that start a compound command rather than name a program.
const SHELL_WORDS: &[&str] = &["case", "for", "function", "if", "select", "until", "while"];

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests;
