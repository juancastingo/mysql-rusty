use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Dialect {
    #[default]
    MySql,
    Postgres,
    Sqlite,
}

#[allow(dead_code)]
impl Dialect {
    pub fn quote_ident(&self, s: &str) -> String {
        match self {
            Self::MySql => format!("`{}`", s.replace('`', "``")),
            Self::Postgres | Self::Sqlite => format!("\"{}\"", s.replace('"', "\"\"")),
        }
    }

    pub fn quote_qualified(&self, db: &str, t: &str) -> String {
        if db.trim().is_empty() {
            self.quote_ident(t)
        } else {
            format!("{}.{}", self.quote_ident(db), self.quote_ident(t))
        }
    }

    pub fn quote_table_ref(&self, table_ref: &str) -> String {
        let trimmed = table_ref.trim();
        if let Some((schema, tbl)) = trimmed.split_once('.') {
            let s = schema.trim().trim_matches(|c| c == '`' || c == '"');
            let t = tbl.trim().trim_matches(|c| c == '`' || c == '"');
            self.quote_qualified(s, t)
        } else {
            let t = trimmed.trim_matches(|c| c == '`' || c == '"');
            self.quote_ident(t)
        }
    }

    pub fn string_literal(&self, s: &str) -> String {
        match self {
            Self::MySql => {
                let escaped = s
                    .replace('\\', "\\\\")
                    .replace('\'', "''")
                    .replace('\n', "\\n")
                    .replace('\r', "\\r")
                    .replace('\0', "\\0")
                    .replace('\x1a', "\\Z");
                format!("'{escaped}'")
            }
            Self::Postgres | Self::Sqlite => {
                let escaped = s.replace('\'', "''");
                format!("'{escaped}'")
            }
        }
    }

    pub fn bytes_literal(&self, bytes: &[u8]) -> String {
        use std::fmt::Write;
        let mut hex = String::with_capacity(bytes.len() * 2 + 12);
        match self {
            Self::MySql | Self::Sqlite => {
                hex.push_str("X'");
                for b in bytes {
                    let _ = write!(hex, "{b:02X}");
                }
                hex.push('\'');
            }
            Self::Postgres => {
                hex.push_str("'\\x");
                for b in bytes {
                    let _ = write!(hex, "{b:02X}");
                }
                hex.push_str("'::bytea");
            }
        }
        hex
    }

    pub fn bool_literal(&self, b: bool) -> &'static str {
        match self {
            Self::Postgres => {
                if b {
                    "TRUE"
                } else {
                    "FALSE"
                }
            }
            Self::MySql | Self::Sqlite => {
                if b {
                    "1"
                } else {
                    "0"
                }
            }
        }
    }

    pub fn limit_clause(&self, n: usize) -> String {
        format!("LIMIT {n}")
    }

    pub fn supports_use_database(&self) -> bool {
        matches!(self, Self::MySql)
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::MySql => "MySQL / MariaDB",
            Self::Postgres => "PostgreSQL",
            Self::Sqlite => "SQLite",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quote_ident_and_qualified() {
        assert_eq!(Dialect::MySql.quote_ident("a`b"), "`a``b`");
        assert_eq!(Dialect::Postgres.quote_ident("a\"b"), "\"a\"\"b\"");
        assert_eq!(Dialect::Sqlite.quote_ident("users"), "\"users\"");

        assert_eq!(
            Dialect::MySql.quote_qualified("app", "users"),
            "`app`.`users`"
        );
        assert_eq!(
            Dialect::Postgres.quote_qualified("public", "users"),
            "\"public\".\"users\""
        );
        assert_eq!(Dialect::Sqlite.quote_qualified("", "users"), "\"users\"");
    }

    #[test]
    fn test_string_literal_and_capabilities() {
        assert_eq!(Dialect::MySql.string_literal("a'b\\c"), "'a''b\\\\c'");
        assert_eq!(Dialect::Postgres.string_literal("a'b\\c"), "'a''b\\c'");
        assert_eq!(Dialect::Sqlite.string_literal("a'b"), "'a''b'");
        assert_eq!(Dialect::MySql.limit_clause(100), "LIMIT 100");
        assert!(Dialect::MySql.supports_use_database());
        assert!(!Dialect::Postgres.supports_use_database());
        assert!(!Dialect::Sqlite.supports_use_database());
    }
}
