//! Shell command execution policy: allowlist, denylist and wrappers.
//!
//! Why this exists: when a command is evaluated against a denylist by its
//! first token, the block is evaded in a second. "env rm -rf /", "command -p rm",
//! "exec -a innocent sudo rm" or an "rm" with the backslash escaped all pass
//! the filter if the filter only looks at the beginning of the string. This
//! module does three things:
//!
//! 1. It detects the shell syntax that chains or redirects (";", "|", "&", "<",
//!    ">", "(", ")", the backtick, "$(...)", the brace expansion and the line
//!    break), which is the usual way to chain a second command in a line that
//!    "only" holds one allowed command.
//! 2. It unwraps the wrappers ("env", "command", "exec") with their options,
//!    so that the real command is the one compared with the list.
//! 3. It compares the base name of the real command (without directory) and the
//!    command as it is, so that "/bin/rm" and "rm" are blocked alike.
//!
//! It is pure logic: it touches neither the file system nor the environment.
//! The module that consumes it decides what to do with the verdict;
//! "rust-core/src/tool_policy.rs" is the natural place to connect it to the tool
//! audit.
//!
//! Provenance of the idea: XRSec/Aura, file "src-tauri/src/security.rs"
//! (symbols "has_restricted_shell_syntax" and "validate_shell_policy"). That
//! repository publishes NO license, so there is no copyright grant: this is NOT a
//! copy, it is a reimplementation of the idea with another structure and another
//! vocabulary.

use std::collections::HashSet;

/// How deep a wrapper inside a wrapper can be nested before giving up.
///
/// With 32 levels nobody arrives: it is there so that a pathological chain is
/// not processed forever.
const MAX_WRAPPER_DEPTH: usize = 32;

/// The backtick: in the shell it runs what is quoted between them.
const BACKTICK: char = 96 as char;

/// Mode of the shell policy that is going to be applied to a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellPolicy {
    /// Any command is accepted. Only its base name is returned.
    Unrestricted,
    /// Only the commands of the allowlist pass.
    Allowlist,
    /// Everything passes except what is in the denylist.
    Denylist,
}

impl ShellPolicy {
    /// Turns the configuration text into a policy mode.
    ///
    /// It accepts the canonical names ("unrestricted", "allowlist", "denylist")
    /// and the aliases the rest of the daemon uses ("off", "on", "warn").
    pub fn parse(value: &str) -> Result<Self, ShellPolicyError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "unrestricted" | "off" | "false" => Ok(Self::Unrestricted),
            "allowlist" => Ok(Self::Allowlist),
            "denylist" | "on" | "true" | "block" => Ok(Self::Denylist),
            other => Err(ShellPolicyError::UnknownPolicy(other.to_string())),
        }
    }

    /// Canonical name of the mode, to write it in the configuration or in a
    /// report.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unrestricted => "unrestricted",
            Self::Allowlist => "allowlist",
            Self::Denylist => "denylist",
        }
    }
}

/// Why a command is rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellPolicyError {
    /// The command was empty or only spaces.
    EmptyCommand,
    /// The name of the policy is none of the known ones.
    UnknownPolicy(String),
    /// The command chains, redirects, groups or substitutes: syntax not allowed.
    RestrictedSyntax,
    /// The command is not in the allowlist.
    NotAllowed(String),
    /// The command is in the denylist.
    Blocked(String),
    /// The command is built with a variable, so it cannot be known which one.
    DynamicExpansion,
    /// There are too many nested wrappers.
    WrapperNesting,
}

impl std::fmt::Display for ShellPolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyCommand => write!(f, "the command is empty"),
            Self::UnknownPolicy(name) => write!(f, "unknown shell policy: {name}"),
            Self::RestrictedSyntax => write!(
                f,
                "the command chains, redirects, groups or substitutes, and that is not allowed with this policy"
            ),
            Self::NotAllowed(name) => write!(f, "the command '{name}' is not in the allowlist"),
            Self::Blocked(name) => write!(f, "the command '{name}' is in the denylist"),
            Self::DynamicExpansion => write!(
                f,
                "the command is built from a variable, so it cannot be checked"
            ),
            Self::WrapperNesting => write!(f, "too many nested command wrappers"),
        }
    }
}

impl std::error::Error for ShellPolicyError {}

/// A word of the command, already tokenized.
#[derive(Debug, Clone)]
struct Word {
    /// The text of the word, without the quotes and without the escapes
    /// resolved.
    text: String,
    /// Whether it carries a dollar sign that the shell expands.
    expandable: bool,
    /// Whether it has the shape of an environment assignment ("NAME=value").
    assignment: bool,
}

/// Splits a shell line into words, understanding quotes and escapes.
///
/// It is not a full shell parser: it does not resolve expansions, nor pipes, nor
/// substitutions. It only leaves each word with its text and two marks (whether
/// it expands and whether it is an assignment), which is what the policy check
/// needs.
fn tokenize(command: &str) -> Vec<Word> {
    let chars: Vec<char> = command.chars().collect();
    let mut words: Vec<Word> = Vec::new();
    let mut index = 0;

    while index < chars.len() {
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index >= chars.len() {
            break;
        }

        let mut text = String::new();
        let mut expandable = false;
        let mut assignment = false;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut plain_before_eq = true;
        let mut saw_eq = false;

        while index < chars.len() {
            let ch = chars[index];
            if escaped {
                text.push(ch);
                escaped = false;
                if !saw_eq {
                    plain_before_eq = false;
                }
                index += 1;
                continue;
            }
            if ch == '\\' && quote != Some('\'') {
                escaped = true;
                if !saw_eq {
                    plain_before_eq = false;
                }
                index += 1;
                continue;
            }
            match quote {
                Some('\'') => {
                    if ch == '\'' {
                        quote = None;
                    } else {
                        text.push(ch);
                    }
                }
                Some('"') => {
                    if ch == '"' {
                        quote = None;
                    } else {
                        if ch == '$' {
                            expandable = true;
                        }
                        text.push(ch);
                    }
                }
                None => {
                    if ch.is_whitespace() {
                        break;
                    }
                    if ch == '\'' || ch == '"' {
                        quote = Some(ch);
                        if !saw_eq {
                            plain_before_eq = false;
                        }
                    } else {
                        if ch == '$' {
                            expandable = true;
                        }
                        if ch == '=' && !saw_eq {
                            saw_eq = true;
                            assignment = plain_before_eq && is_shell_identifier(&text);
                        }
                        text.push(ch);
                    }
                }
                _ => unreachable!(),
            }
            index += 1;
        }

        words.push(Word {
            text,
            expandable,
            assignment,
        });
    }

    words
}

/// A shell identifier: a letter or "_" first, and then letters, digits or "_".
fn is_shell_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// Base name of a command: what comes after the last slash.
fn command_basename(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

/// Detects shell syntax that chains or redirects.
///
/// The dangerous ones are considered ";", "|", "&", "<", ">", "(", ")", the
/// backtick, the "$(...)" substitution, the brace expansion and the line break.
/// Inside single quotes there is nothing dangerous; inside double quotes only
/// the backtick and the substitutions with a dollar sign count.
pub fn has_restricted_shell_syntax(command: &str) -> bool {
    let chars: Vec<char> = command.chars().collect();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut index = 0;

    while index < chars.len() {
        let ch = chars[index];
        if ch == '\n' || ch == '\r' {
            return true;
        }
        if escaped {
            escaped = false;
            index += 1;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            index += 1;
            continue;
        }
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                }
            }
            Some('"') => {
                if ch == '"' {
                    quote = None;
                } else if ch == BACKTICK
                    || (ch == '$' && matches!(chars.get(index + 1), Some('(' | '{')))
                {
                    return true;
                }
            }
            None => match ch {
                '\'' | '"' => quote = Some(ch),
                ';' | '|' | '&' | '<' | '>' | '(' | ')' => return true,
                BACKTICK => return true,
                '$' if matches!(chars.get(index + 1), Some('(' | '{' | '\'')) => return true,
                _ => {}
            },
            _ => unreachable!(),
        }
        index += 1;
    }

    false
}

/// Drops the environment assignments ("FOO=1") from the head of the list.
fn skip_assignments(words: &mut Vec<Word>) {
    while words.first().is_some_and(|word| word.assignment) {
        words.remove(0);
    }
}

/// Consumes the options of "env" and leaves the words of the real command.
///
/// "env" accepts options with a value ("-u NAME", "-C DIR", "--unset=NAME",
/// "-S STRING") and without one ("-i"). "--split-string" splits its value into
/// words, which are put in front of the ones that were left.
fn consume_env_options(words: &mut Vec<Word>) {
    while let Some(front) = words.first() {
        let arg = front.text.as_str();
        if arg == "--" {
            words.remove(0);
            return;
        }
        if arg == "--split-string" {
            words.remove(0);
            if words.is_empty() {
                return;
            }
            let script = words.remove(0).text;
            let mut split = tokenize(&script);
            split.append(words);
            *words = split;
            return;
        }
        if let Some(rest) = arg.strip_prefix("--split-string=").map(str::to_string) {
            words.remove(0);
            let mut split = tokenize(&rest);
            split.append(words);
            *words = split;
            return;
        }
        if arg == "--unset" || arg == "-u" {
            words.remove(0);
            if !words.is_empty() {
                words.remove(0);
            }
            continue;
        }
        if arg.starts_with("--unset=") {
            words.remove(0);
            continue;
        }
        if arg == "-C" || arg == "--chdir" {
            words.remove(0);
            if !words.is_empty() {
                words.remove(0);
            }
            continue;
        }
        if arg.starts_with("--chdir=") {
            words.remove(0);
            continue;
        }
        if arg == "-S" {
            words.remove(0);
            if words.is_empty() {
                return;
            }
            let script = words.remove(0).text;
            let mut split = tokenize(&script);
            split.append(words);
            *words = split;
            return;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            words.remove(0);
            continue;
        }
        return;
    }
}

/// Consumes the options of "command" ("-p", "-v", "-V").
fn consume_command_options(words: &mut Vec<Word>) {
    while let Some(front) = words.first() {
        let arg = front.text.as_str();
        if arg == "--" {
            words.remove(0);
            return;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            words.remove(0);
            continue;
        }
        return;
    }
}

/// Consumes the options of "exec" ("-a ARG0", "-c", "-l").
fn consume_exec_options(words: &mut Vec<Word>) {
    while let Some(front) = words.first() {
        let arg = front.text.as_str();
        if arg == "--" {
            words.remove(0);
            return;
        }
        if arg == "-a" {
            words.remove(0);
            if !words.is_empty() {
                words.remove(0);
            }
            continue;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            words.remove(0);
            continue;
        }
        return;
    }
}

/// Unwraps "env", "command" and "exec" until the real command is left.
///
/// It returns the words of the real command. If the command is built with a
/// variable, the expansion check is done by the caller.
fn unwrap_command(words: Vec<Word>) -> Result<Vec<Word>, ShellPolicyError> {
    let mut words = words;
    for _ in 0..MAX_WRAPPER_DEPTH {
        skip_assignments(&mut words);
        let Some(first) = words.first() else {
            return Ok(words);
        };
        let base = command_basename(&first.text);
        match base {
            "env" => {
                words.remove(0);
                consume_env_options(&mut words);
            }
            "command" => {
                words.remove(0);
                consume_command_options(&mut words);
            }
            "exec" => {
                words.remove(0);
                consume_exec_options(&mut words);
            }
            _ => return Ok(words),
        }
    }
    Err(ShellPolicyError::WrapperNesting)
}

/// Validates a command against the policy and returns the base name of the real
/// command.
///
/// In "Unrestricted" mode only the base name is returned. In "Allowlist" mode
/// the command has to be in the allowlist. In "Denylist" mode the command cannot
/// be in the denylist, and the chaining syntax is forbidden in both closed
/// modes.
pub fn validate_shell_command(
    command: &str,
    policy: ShellPolicy,
    allowlist: &HashSet<String>,
    denylist: &HashSet<String>,
) -> Result<String, ShellPolicyError> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err(ShellPolicyError::EmptyCommand);
    }

    let words = tokenize(trimmed);
    if words.is_empty() {
        return Err(ShellPolicyError::EmptyCommand);
    }

    match policy {
        ShellPolicy::Unrestricted => {
            let mut words = words;
            skip_assignments(&mut words);
            let first = words.first().ok_or(ShellPolicyError::EmptyCommand)?;
            Ok(command_basename(&first.text).to_string())
        }
        ShellPolicy::Allowlist => {
            if has_restricted_shell_syntax(trimmed) {
                return Err(ShellPolicyError::RestrictedSyntax);
            }
            let mut words = words;
            skip_assignments(&mut words);
            let first = words
                .first()
                .ok_or(ShellPolicyError::EmptyCommand)?
                .text
                .clone();
            let effective = unwrap_command(words)?;
            let effective_base = effective
                .first()
                .map(|word| command_basename(&word.text).to_string())
                .unwrap_or_default();
            let first_base = command_basename(&first).to_string();
            if allowlist.contains(&effective_base) || allowlist.contains(&first_base) {
                Ok(effective_base)
            } else {
                Err(ShellPolicyError::NotAllowed(effective_base))
            }
        }
        ShellPolicy::Denylist => {
            if has_restricted_shell_syntax(trimmed) {
                return Err(ShellPolicyError::RestrictedSyntax);
            }
            let effective = unwrap_command(words)?;
            let Some(first) = effective.first() else {
                return Err(ShellPolicyError::EmptyCommand);
            };
            if first.expandable {
                return Err(ShellPolicyError::DynamicExpansion);
            }
            let base = command_basename(&first.text).to_string();
            if denylist.contains(&first.text) || denylist.contains(&base) {
                return Err(ShellPolicyError::Blocked(base));
            }
            Ok(base)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deny(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn allow(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_denylist_is_not_evaded_with_wrappers() {
        let allowlist = HashSet::new();
        let denylist = deny(&["rm", "sudo"]);
        let cases = [
            "rm -rf /",
            "/bin/rm -rf /",
            "./rm file.txt",
            "'rm' file.txt",
            "\"rm\" file.txt",
            "\\rm file.txt",
            "r\\m file.txt",
            "'r'm file.txt",
            "/bin/'rm' file.txt",
            "FOO=1 BAR=\"a b\" /bin/rm -rf",
            "env rm -rf",
            "env -i -u HOME PATH=/bin /bin/rm",
            "env -S \"/bin/rm -rf\"",
            "env --split-string \"/bin/rm -rf\"",
            "command -p /bin/rm",
            "exec -a decoy /usr/bin/sudo",
            "FOO=1 command -p env -i \\rm -rf",
        ];
        for case in cases {
            let result = validate_shell_command(case, ShellPolicy::Denylist, &allowlist, &denylist);
            assert!(
                result.is_err(),
                "'{case}' should be blocked and returned {result:?}"
            );
        }
    }

    #[test]
    fn the_denylist_lets_the_normal_commands_through() {
        let allowlist = HashSet::new();
        let denylist = deny(&["rm", "sudo"]);
        for case in [
            "echo ok",
            "FOO=1 echo ok",
            "env echo ok",
            "command -v echo",
            "echo $HOME",
            "ls -la /tmp",
        ] {
            let result = validate_shell_command(case, ShellPolicy::Denylist, &allowlist, &denylist);
            assert!(result.is_ok(), "'{case}' should pass: {result:?}");
        }
    }

    #[test]
    fn the_allowlist_rejects_chaining_and_substitution() {
        let allowlist = allow(&["echo"]);
        let denylist = HashSet::new();
        assert!(
            validate_shell_command("echo ok", ShellPolicy::Allowlist, &allowlist, &denylist)
                .is_ok()
        );
        let grave = 96u8 as char;
        let with_backtick = format!("echo {grave}uname{grave}");
        let with_expansion = ["echo \"$", "{HOME}\""].concat();
        let with_escapes = "echo $'\\x72\\x6d'";
        for case in [
            "echo ok; uname -a",
            "echo ok | tee /tmp/x",
            "echo ok && uname -a",
            "echo $(uname)",
            with_backtick.as_str(),
            with_expansion.as_str(),
            with_escapes,
            "echo ok > /tmp/x",
        ] {
            assert!(
                validate_shell_command(case, ShellPolicy::Allowlist, &allowlist, &denylist)
                    .is_err(),
                "'{case}' should be rejected"
            );
        }
        // What goes between single quotes is text, not syntax.
        assert!(validate_shell_command(
            "echo 'a;b'",
            ShellPolicy::Allowlist,
            &allowlist,
            &denylist
        )
        .is_ok());
        let with_braces = ["echo '", "{HOME}'"].concat();
        assert!(validate_shell_command(
            with_braces.as_str(),
            ShellPolicy::Allowlist,
            &allowlist,
            &denylist
        )
        .is_ok());
    }

    #[test]
    fn the_allowlist_also_rejects_what_is_not_in_it() {
        let allowlist = allow(&["echo"]);
        let denylist = HashSet::new();
        assert!(
            validate_shell_command("rm -rf /", ShellPolicy::Allowlist, &allowlist, &denylist)
                .is_err()
        );
        // "env" cannot be used as a trampoline to sneak a command out of the
        // list.
        assert!(validate_shell_command(
            "env rm -rf /",
            ShellPolicy::Allowlist,
            &allowlist,
            &denylist
        )
        .is_err());
    }

    #[test]
    fn a_variable_command_cannot_be_checked() {
        let allowlist = HashSet::new();
        let denylist = deny(&["rm"]);
        assert_eq!(
            validate_shell_command("A=rm $A", ShellPolicy::Denylist, &allowlist, &denylist),
            Err(ShellPolicyError::DynamicExpansion)
        );
    }

    #[test]
    fn the_unrestricted_mode_returns_the_base_name() {
        let allowlist = HashSet::new();
        let denylist = HashSet::new();
        assert_eq!(
            validate_shell_command(
                "/usr/bin/env FOO=1 /bin/ls -la",
                ShellPolicy::Unrestricted,
                &allowlist,
                &denylist
            )
            .unwrap(),
            "env"
        );
    }

    #[test]
    fn the_policy_is_parsed_with_its_aliases() {
        assert_eq!(
            ShellPolicy::parse("denylist").unwrap(),
            ShellPolicy::Denylist
        );
        assert_eq!(ShellPolicy::parse("ON").unwrap(), ShellPolicy::Denylist);
        assert_eq!(
            ShellPolicy::parse("allowlist").unwrap(),
            ShellPolicy::Allowlist
        );
        assert_eq!(
            ShellPolicy::parse("off").unwrap(),
            ShellPolicy::Unrestricted
        );
        assert!(matches!(
            ShellPolicy::parse("invented"),
            Err(ShellPolicyError::UnknownPolicy(_))
        ));
    }

    #[test]
    fn an_empty_command_is_rejected() {
        let allowlist = HashSet::new();
        let denylist = HashSet::new();
        assert_eq!(
            validate_shell_command("   ", ShellPolicy::Denylist, &allowlist, &denylist),
            Err(ShellPolicyError::EmptyCommand)
        );
    }
}
