//! Guard of the database schema: drift and pinned fingerprint.
//!
//! WHY THIS MODULE EXISTS:
//!
//! The schema of a store is not a file: it is the result of a chain of
//! migrations, and every module of the daemon adds its own tables. The
//! classic failure is that **a migration forgets a step**: the new code
//! expects a column that the old databases do not have, and the error
//! shows up two weeks later, in a path nobody exercised ("column not
//! found"), instead of at boot.
//!
//! IDEA 1: THE ANSWER IS "RUN THE MIGRATIONS ON A BRAND NEW DATABASE", NOT
//! "WRITE THE SCHEMA DOWN BY HAND".
//!
//! The upstream does not keep a list of the schema: it mounts an empty
//! in-memory database, runs the very same migrations on it and takes its
//! catalogue as the **expected answer**. That way, any new object created
//! by any module is covered without anyone having to register it.
//!
//! IDEA 2: A PINNED FINGERPRINT. THE SCHEMA CHANGES, THE VERSION CHANGES
//! TOO.
//!
//! The schema has a fingerprint (a hash of its shape). That fingerprint is
//! pinned in the schema version history. If the schema changes and the
//! version does not go up, the daemon is opening a database it does not
//! understand: the old binary decides "I know this version" by version
//! number and opens a database with a different schema. Checking the
//! history forces the version to go up, and also forces the history not to
//! be edited afterwards (the old lines stay as they were).
//!
//! IDEA 3: TABLES ARE COMPARED BY COLUMNS, NOT BY TEXT.
//!
//! `ALTER TABLE ADD COLUMN` rewrites the creation text that the engine
//! stores, so an already updated database has a different text than a
//! freshly created one **even when they are equivalent**. Comparing the
//! whole text would give a false positive on every updated database.
//! That is why tables are compared by columns (name, type, NOT NULL,
//! default value, primary key position); indexes, triggers and views are
//! compared by their normalised text.
//!
//! ORIGIN (reverse engineering campaign, batch 2): `Eden-Sun/agents-manager`,
//! `crates/am-base/src/db/schema_guard.rs` (`check_drift_with`,
//! `constraint_defs`, `normalize_sql`, `fingerprint`, `check_pinned`).
//! DESTINATION: `rust-core/src/schema_drift.rs` (its own new module; this module
//! does NOT edit `store_manager.rs`, which is shared).
//!
//! DAEMON CONVENTIONS: code and documentation in English, no `panic!` in the
//! library, and its own test inside the file.

/// Definition of a column, as the engine catalogue returns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDefinition {
    /// Name of the column.
    pub name: String,
    /// Declared type.
    pub column_type: String,
    /// `true` when it is `NOT NULL`.
    pub not_null: bool,
    /// Default value, exactly as the engine declares it.
    pub default_value: Option<String>,
    /// Position inside the primary key (0 = not part of the key).
    pub key_ordinal: i64,
}

/// A schema object created by the program (table, index, trigger or view).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaObject {
    /// Class of the object: `table`, `index`, `trigger` or `view`.
    pub class: String,
    /// Name of the object.
    pub name: String,
    /// Table it belongs to (for the objects that hang from one).
    pub table: String,
    /// Creation text, already normalised.
    pub sql: String,
    /// Columns of the table (empty for the other objects).
    pub columns: Vec<String>,
    /// Definition of every column (empty for the other objects).
    pub definitions: Vec<ColumnDefinition>,
}

/// Lists the differences between the expected schema and the real one.
///
/// Returns one line per problem, in English, ready to be shown. The
/// objects that are left over (remains of removed functions) are **not**
/// considered drift: having extra objects does not break anything, missing
/// ones do.
#[must_use]
pub fn drift(expected: &[SchemaObject], actual: &[SchemaObject]) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for object in expected {
        let found = actual
            .iter()
            .find(|o| o.class == object.class && o.name == object.name);
        let Some(real) = found else {
            problems.push(format!(
                "the program creates {} {} and this database does not have it: `{}`",
                object.class, object.name, object.sql
            ));
            continue;
        };
        if object.class == "table" {
            problems.extend(compare_table(object, real));
        } else if object.sql != real.sql {
            problems.push(format!(
                "{} {} is defined in another way: the program says `{}` and the database `{}`",
                object.class, object.name, object.sql, real.sql
            ));
        }
    }
    problems
}

/// Compares two tables by columns and definitions.
fn compare_table(expected: &SchemaObject, real: &SchemaObject) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for column in &expected.columns {
        if !real
            .columns
            .iter()
            .any(|c| c.eq_ignore_ascii_case(column))
        {
            problems.push(format!(
                "the table {} is missing the column {column}",
                expected.name
            ));
        }
    }
    for definition in &expected.definitions {
        let counterpart = real
            .definitions
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(&definition.name));
        let Some(counterpart) = counterpart else {
            continue;
        };
        let expected_type = definition.column_type.to_ascii_uppercase();
        let real_type = counterpart.column_type.to_ascii_uppercase();
        let expected_default = definition.default_value.as_deref().map(str::trim);
        let real_default = counterpart.default_value.as_deref().map(str::trim);
        if expected_type != real_type
            || definition.not_null != counterpart.not_null
            || expected_default != real_default
            || definition.key_ordinal != counterpart.key_ordinal
        {
            problems.push(format!(
                "the column {}.{} is defined in another way: the database has type `{}`, NOT NULL {}, default value {:?} and key position {}; the program wants type `{}`, NOT NULL {}, default value {:?} and key position {}.\nChanging the type or the default value requires rebuilding the table: it is a non additive migration and has to be handled by hand.",
                expected.name,
                definition.name,
                counterpart.column_type,
                counterpart.not_null,
                counterpart.default_value,
                counterpart.key_ordinal,
                definition.column_type,
                definition.not_null,
                definition.default_value,
                definition.key_ordinal
            ));
        }
    }
    problems
}

/// Dumps the schema, one line per object, in a stable order.
///
/// It is the input of the fingerprint: if the dump is stable, the
/// fingerprint is too. The columns of every table are dumped as well, with
/// their type, their `NOT NULL`, their default value and their key
/// position, because the creation text may come summarised and the
/// fingerprint has to notice a change in any column (a changed type or
/// default value with the rest of the schema untouched).
#[must_use]
pub fn dump(objects: &[SchemaObject]) -> String {
    let mut out = String::new();
    for o in objects {
        out.push_str(&format!(
            "{} {} ON {}: {}\n",
            o.class, o.name, o.table, o.sql
        ));
        if o.class == "table" {
            for definition in &o.definitions {
                out.push_str(&format!(
                    "  col {} {} {} {:?} {}\n",
                    definition.name,
                    definition.column_type,
                    definition.not_null,
                    definition.default_value,
                    definition.key_ordinal
                ));
            }
        }
    }
    out
}

/// Fingerprint of the schema: 64-bit FNV-1a of the dump, in hexadecimal.
///
/// The standard library hash is not used because it does not guarantee
/// stability across versions: the fingerprint is pinned in the schema
/// history and has to come out the same in a year.
#[must_use]
pub fn fingerprint(objects: &[SchemaObject]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in dump(objects).bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Error of the pinned history check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedError {
    /// The version history is empty.
    EmptyHistory,
    /// The versions of the history do not go up one by one.
    OutOfOrderVersion {
        /// Previous version.
        previous: i64,
        /// Next version.
        next: i64,
    },
    /// The schema changed and the version did not go up.
    FingerprintChanged {
        /// Pinned version.
        version: i64,
        /// Fingerprint that was pinned in that version.
        pinned: String,
        /// Current fingerprint.
        current: String,
    },
}

impl std::fmt::Display for PinnedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PinnedError::EmptyHistory => {
                write!(f, "the schema history is empty")
            }
            PinnedError::OutOfOrderVersion { previous, next } => write!(
                f,
                "the versions of the history have to go up one by one: after {previous} comes {next}"
            ),
            PinnedError::FingerprintChanged {
                version,
                pinned,
                current,
            } => write!(
                f,
                "the schema changed but the version is still {version} (that version pinned the fingerprint {pinned} and now it is {current}).\nAppend a line at the end of the history with the next version and this fingerprint, and do NOT edit the old lines: the old binary decides whether it knows a database by its version number, so if the version does not move it will open a database with a schema it does not understand (this also happens if only an index, a trigger or a constraint changes)."
            ),
        }
    }
}

impl std::error::Error for PinnedError {}

/// Checks that the current fingerprint is the one pinned by the last version.
///
/// The history is a list of `(version, fingerprint)` in order. It is also
/// checked that the versions go up one by one: a history with a jump means
/// that somebody skipped a migration.
pub fn check_pinned(
    current_fingerprint: &str,
    history: &[(i64, &str)],
) -> Result<(), PinnedError> {
    let Some(&(version, pinned)) = history.last() else {
        return Err(PinnedError::EmptyHistory);
    };
    for pair in history.windows(2) {
        if pair[1].0 != pair[0].0 + 1 {
            return Err(PinnedError::OutOfOrderVersion {
                previous: pair[0].0,
                next: pair[1].0,
            });
        }
    }
    if current_fingerprint != pinned {
        return Err(PinnedError::FingerprintChanged {
            version,
            pinned: pinned.to_owned(),
            current: current_fingerprint.to_owned(),
        });
    }
    Ok(())
}

/// Extracts the constraint clauses of a table creation text.
///
/// They are compared **as a set of clauses**, not as the whole text: the
/// engine appends the new columns at the end of the text it stores, so the
/// full text is useless for comparing. The clauses with `CHECK`,
/// `UNIQUE(...)`, `FOREIGN KEY(...)` and `REFERENCES` are kept, and the
/// others are discarded (the column comparison takes care of those).
#[must_use]
pub fn constraint_defs(sql: &str) -> Vec<String> {
    const KEYS: [&str; 4] = ["CHECK", "UNIQUE(", "FOREIGN KEY(", "REFERENCES"];
    let Some(open) = sql.find('(') else {
        return Vec::new();
    };
    let body = &sql[open + 1..];
    let mut definitions: Vec<&str> = Vec::new();
    let mut depth: i32 = 0;
    let mut start: usize = 0;
    let mut in_quote: Option<char> = None;
    let mut iter = body.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        if let Some(quote) = in_quote {
            if c == quote {
                if iter.peek().map(|(_, n)| *n) == Some(quote) {
                    iter.next();
                } else {
                    in_quote = None;
                }
            }
            continue;
        }
        match c {
            '\'' | '"' => in_quote = Some(c),
            '(' => depth += 1,
            ')' if depth == 0 => {
                definitions.push(&body[start..i]);
                break;
            }
            ')' => depth -= 1,
            ',' if depth == 0 => {
                definitions.push(&body[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    let mut out: Vec<String> = definitions
        .into_iter()
        .map(str::trim)
        .filter(|d| {
            let upper = d.to_ascii_uppercase();
            KEYS.iter().any(|k| upper.contains(*k))
        })
        .map(str::to_string)
        .collect();
    out.sort();
    out
}

/// Normalises an SQL text so that it can be compared.
///
/// It removes the line comments, collapses the whitespace and removes the
/// spaces that are left over around the parentheses, the commas and the
/// operators. The content between quotes is left untouched.
#[must_use]
pub fn normalize_sql(sql: &str) -> String {
    const STICKY: &[char] = &['(', ')', ',', ';', '=', '<', '>', '!'];
    let mut out = String::with_capacity(sql.len());
    let mut space = false;
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '-' && chars.peek() == Some(&'-') {
            for c in chars.by_ref() {
                if c == '\n' {
                    break;
                }
            }
            space = true;
            continue;
        }
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() && !out.ends_with(STICKY) && !STICKY.contains(&c) {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(
        name: &str,
        column_type: &str,
        not_null: bool,
        default_value: Option<&str>,
        key_ordinal: i64,
    ) -> ColumnDefinition {
        ColumnDefinition {
            name: name.to_owned(),
            column_type: column_type.to_owned(),
            not_null,
            default_value: default_value.map(str::to_owned),
            key_ordinal,
        }
    }

    fn table(
        name: &str,
        columns: &[&str],
        definitions: Vec<ColumnDefinition>,
    ) -> SchemaObject {
        SchemaObject {
            class: "table".to_owned(),
            name: name.to_owned(),
            table: name.to_owned(),
            sql: format!("CREATE TABLE {name} (id TEXT PRIMARY KEY)"),
            columns: columns.iter().map(|n| (*n).to_owned()).collect(),
            definitions,
        }
    }

    fn index(name: &str, sql: &str) -> SchemaObject {
        SchemaObject {
            class: "index".to_owned(),
            name: name.to_owned(),
            table: "things".to_owned(),
            sql: sql.to_owned(),
            columns: Vec::new(),
            definitions: Vec::new(),
        }
    }

    #[test]
    fn an_identical_table_gives_no_drift() {
        let expected = vec![table(
            "things",
            &["id", "name"],
            vec![
                column("id", "TEXT", true, None, 1),
                column("name", "TEXT", false, None, 0),
            ],
        )];
        let actual = vec![table(
            "things",
            &["id", "name"],
            vec![
                column("id", "TEXT", true, None, 1),
                column("name", "TEXT", false, None, 0),
            ],
        )];
        assert!(drift(&expected, &actual).is_empty());
    }

    #[test]
    fn a_missing_table_gives_drift() {
        let expected = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let problems = drift(&expected, &[]);
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains("things"), "{:?}", problems);
    }

    #[test]
    fn a_missing_column_gives_drift() {
        let expected = vec![table(
            "things",
            &["id", "extra"],
            vec![
                column("id", "TEXT", true, None, 1),
                column("extra", "TEXT", false, None, 0),
            ],
        )];
        let actual = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let problems = drift(&expected, &actual);
        assert_eq!(problems.len(), 1);
        assert!(
            problems[0].contains("is missing the column extra"),
            "{:?}",
            problems
        );
    }

    #[test]
    fn a_column_with_another_definition_gives_drift() {
        let expected = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let actual = vec![table(
            "things",
            &["id"],
            vec![column("id", "INTEGER", false, None, 0)],
        )];
        let problems = drift(&expected, &actual);
        assert_eq!(problems.len(), 1);
        assert!(
            problems[0].contains("is defined in another way"),
            "{:?}",
            problems
        );
    }

    #[test]
    fn an_index_with_another_text_gives_drift() {
        let expected = vec![index("idx_things", "CREATE INDEX idx_things ON things(id)")];
        let actual = vec![index(
            "idx_things",
            "CREATE INDEX idx_things ON things(name)",
        )];
        assert_eq!(drift(&expected, &actual).len(), 1);
    }

    #[test]
    fn having_extra_objects_is_not_drift() {
        let expected = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let actual = vec![
            table("things", &["id"], vec![column("id", "TEXT", true, None, 1)]),
            index("idx_left_over", "CREATE INDEX idx_left_over ON things(id)"),
        ];
        assert!(drift(&expected, &actual).is_empty());
    }

    #[test]
    fn the_fingerprint_is_stable_and_changes_with_the_schema() {
        let objects = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let h = fingerprint(&objects);
        assert_eq!(h, fingerprint(&objects));
        assert_eq!(h.len(), 16);
        let others = vec![table(
            "things",
            &["id"],
            vec![column("id", "INTEGER", true, None, 1)],
        )];
        assert_ne!(h, fingerprint(&others));
    }

    #[test]
    fn a_matching_pinned_fingerprint_gives_no_error() {
        let objects = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let h = fingerprint(&objects);
        let history = vec![(1_i64, "0000000000000000"), (2_i64, h.as_str())];
        assert_eq!(check_pinned(&h, &history), Ok(()));
    }

    #[test]
    fn a_changed_schema_without_a_version_bump_gives_an_error() {
        let objects = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let h = fingerprint(&objects);
        let history = vec![(1_i64, "0000000000000000")];
        let error = check_pinned(&h, &history).expect_err("the fingerprint does not match");
        assert!(matches!(
            error,
            PinnedError::FingerprintChanged { version: 1, .. }
        ));
        let text = error.to_string();
        assert!(text.contains("Append a line at the end of the history"), "{text}");
    }

    #[test]
    fn a_history_with_a_jump_gives_an_error() {
        let objects = vec![table(
            "things",
            &["id"],
            vec![column("id", "TEXT", true, None, 1)],
        )];
        let h = fingerprint(&objects);
        let history = vec![(1_i64, h.as_str()), (3_i64, h.as_str())];
        let error = check_pinned(&h, &history).expect_err("there is a version jump");
        assert!(matches!(
            error,
            PinnedError::OutOfOrderVersion {
                previous: 1,
                next: 3
            }
        ));
    }

    #[test]
    fn an_empty_history_gives_an_error() {
        let error = check_pinned("abc", &[]).expect_err("the history is empty");
        assert_eq!(error, PinnedError::EmptyHistory);
    }

    #[test]
    fn the_normalised_sql_ignores_comments_and_spaces() {
        let a = normalize_sql("CREATE INDEX i ON t (a, b) -- a comment\n");
        let b = normalize_sql("CREATE INDEX i ON t(a,b)");
        assert_eq!(a, b);
    }

    #[test]
    fn the_constraints_are_extracted_and_sorted() {
        let sql = "CREATE TABLE t (id TEXT PRIMARY KEY, email TEXT UNIQUE(email), age INT CHECK(age > 0))";
        let definitions = constraint_defs(sql);
        assert!(
            definitions.iter().any(|d| d.contains("CHECK")),
            "{:?}",
            definitions
        );
        assert!(
            definitions.iter().any(|d| d.contains("UNIQUE(")),
            "{:?}",
            definitions
        );
        assert!(
            !definitions.iter().any(|d| d.contains("PRIMARY KEY")),
            "the primary key is carried by the column order: {:?}",
            definitions
        );
    }

    #[test]
    fn the_constraints_are_not_confused_with_the_text_between_quotes() {
        let sql = "CREATE TABLE t (note TEXT DEFAULT 'a, b')";
        assert!(constraint_defs(sql).is_empty());
    }

    #[test]
    fn without_parentheses_there_are_no_constraints() {
        assert!(constraint_defs("CREATE TABLE t").is_empty());
    }
}
