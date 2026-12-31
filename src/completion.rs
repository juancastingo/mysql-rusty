use crate::db::{ColumnInfo, DatabaseSchema, TableSchema};
use crate::dialect::Dialect;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionKind {
    Database,
    Table,
    Cte,
    Column,
    ForeignKeyJoin,
    Function,
    Keyword,
}

impl CompletionKind {
    pub fn badge(&self) -> &'static str {
        match self {
            Self::Database => "DB",
            Self::Table => "TBL",
            Self::Cte => "CTE",
            Self::Column => "COL",
            Self::ForeignKeyJoin => "JOIN",
            Self::Function => "FN",
            Self::Keyword => "KW",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompletionItem {
    pub label: String,
    pub insert_text: String,
    pub replace_bytes: usize,
    pub detail: String,
    pub type_hint: String,
    pub source_label: String,
    pub is_pk: bool,
    pub is_fk: bool,
    #[allow(dead_code)]
    pub is_nullable: bool,
    pub kind: CompletionKind,
}

#[derive(Debug, Clone, Default)]
pub struct CompletionResult {
    pub token_prefix: String,
    pub items: Vec<CompletionItem>,
    pub missing_databases: Vec<String>,
    pub auto_trigger: bool,
}

pub struct CompletionContext<'a> {
    pub full_sql: &'a str,
    pub cursor_byte: usize,
    pub active_database: &'a str,
    pub schemas: &'a HashMap<String, Arc<DatabaseSchema>>,
    pub databases: &'a [String],
    pub dialect: Dialect,
    pub max_items: usize,
    pub manual_trigger: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedTableRef {
    pub database: Option<String>,
    pub table: String,
    pub alias: Option<String>,
    pub virtual_columns: Option<Vec<ColumnInfo>>,
    #[allow(dead_code)]
    pub paren_depth: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind {
    Word {
        unquoted: String,
        quoted: bool,
        quote_char: Option<char>,
    },
    Dot,
    Comma,
    LParen,
    RParen,
    Semicolon,
    Operator,
    Number,
    StringLiteral {
        closed: bool,
    },
    Comment {
        closed: bool,
    },
}

#[derive(Debug, Clone)]
struct SqlToken {
    kind: TokenKind,
    start: usize,
    end: usize,
}

impl SqlToken {
    fn as_word(&self) -> Option<(&str, bool, Option<char>)> {
        match &self.kind {
            TokenKind::Word {
                unquoted,
                quoted,
                quote_char,
            } => Some((unquoted.as_str(), *quoted, *quote_char)),
            _ => None,
        }
    }

    fn is_unquoted_keyword(&self, kw: &str) -> bool {
        matches!(&self.kind, TokenKind::Word { unquoted, quoted: false, .. } if unquoted.eq_ignore_ascii_case(kw))
    }
}

/// Fault-tolerant SQL lexer that handles unclosed quotes, comments, and identifiers.
fn tokenize_sql(sql: &str) -> Vec<SqlToken> {
    let bytes = sql.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Whitespace
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        // Line comments: `--` or `#`
        if (b == b'-' && i + 1 < len && bytes[i + 1] == b'-') || b == b'#' {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            let closed = i < len && bytes[i] == b'\n';
            tokens.push(SqlToken {
                kind: TokenKind::Comment { closed },
                start,
                end: i,
            });
            continue;
        }

        // Block comment: `/* ... */`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'*' && i + 1 < len && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            tokens.push(SqlToken {
                kind: TokenKind::Comment { closed },
                start,
                end: i,
            });
            continue;
        }

        // Single-quoted string literal `'...'`
        if b == b'\'' {
            let start = i;
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(len);
                    continue;
                }
                if bytes[i] == b'\'' {
                    if i + 1 < len && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            tokens.push(SqlToken {
                kind: TokenKind::StringLiteral { closed },
                start,
                end: i,
            });
            continue;
        }

        // Quoted identifiers: `` `...` ``, `"..."`, `[...]`
        if b == b'`' || b == b'"' || b == b'[' {
            let start = i;
            let open_ch = b as char;
            let close_b = if b == b'[' { b']' } else { b };
            i += 1;
            let mut unquoted = String::new();
            while i < len {
                let cur = bytes[i];
                if cur == close_b {
                    if b != b'[' && i + 1 < len && bytes[i + 1] == close_b {
                        unquoted.push(open_ch);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                let ch = sql[i..].chars().next().unwrap();
                unquoted.push(ch);
                i += ch.len_utf8();
            }
            tokens.push(SqlToken {
                kind: TokenKind::Word {
                    unquoted,
                    quoted: true,
                    quote_char: Some(open_ch),
                },
                start,
                end: i,
            });
            continue;
        }

        // Punctuation
        match b {
            b'.' => {
                tokens.push(SqlToken {
                    kind: TokenKind::Dot,
                    start: i,
                    end: i + 1,
                });
                i += 1;
                continue;
            }
            b',' => {
                tokens.push(SqlToken {
                    kind: TokenKind::Comma,
                    start: i,
                    end: i + 1,
                });
                i += 1;
                continue;
            }
            b'(' => {
                tokens.push(SqlToken {
                    kind: TokenKind::LParen,
                    start: i,
                    end: i + 1,
                });
                i += 1;
                continue;
            }
            b')' => {
                tokens.push(SqlToken {
                    kind: TokenKind::RParen,
                    start: i,
                    end: i + 1,
                });
                i += 1;
                continue;
            }
            b';' => {
                tokens.push(SqlToken {
                    kind: TokenKind::Semicolon,
                    start: i,
                    end: i + 1,
                });
                i += 1;
                continue;
            }
            _ => {}
        }

        // Numbers
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                // Stop if we hit a word-like identifier suffix? No, numbers like 100 or 1.5
                if bytes[i] == b'.' && (i + 1 >= len || !bytes[i + 1].is_ascii_digit()) {
                    break;
                }
                i += 1;
            }
            tokens.push(SqlToken {
                kind: TokenKind::Number,
                start,
                end: i,
            });
            continue;
        }

        // Unquoted word / identifier
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' || !b.is_ascii() {
            let start = i;
            while i < len {
                let ch = sql[i..].chars().next().unwrap();
                if ch.is_alphanumeric() || ch == '_' || ch == '$' {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(SqlToken {
                kind: TokenKind::Word {
                    unquoted: sql[start..i].to_string(),
                    quoted: false,
                    quote_char: None,
                },
                start,
                end: i,
            });
            continue;
        }

        // Multi-char or single-char operators
        let start = i;
        i += 1;
        if i < len {
            let pair = [b, bytes[i]];
            if matches!(
                &pair,
                b"<>" | b"!=" | b"<=" | b">=" | b"::" | b"||" | b"&&" | b"->"
            ) {
                i += 1;
                if pair == *b"->" && i < len && bytes[i] == b'>' {
                    i += 1;
                }
            }
        }
        tokens.push(SqlToken {
            kind: TokenKind::Operator,
            start,
            end: i,
        });
    }

    tokens
}

fn cursor_inside_string_or_comment(tokens: &[SqlToken], cursor_byte: usize) -> bool {
    for tok in tokens {
        match tok.kind {
            TokenKind::StringLiteral { closed } | TokenKind::Comment { closed }
                if cursor_byte > tok.start
                    && (cursor_byte < tok.end || (!closed && cursor_byte == tok.end)) =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Returns the slice of the statement containing the end of `sql_prefix`.
pub(crate) fn current_statement_prefix(sql_prefix: &str) -> &str {
    let tokens = tokenize_sql(sql_prefix);
    let mut last_semi_end = 0;
    for tok in &tokens {
        if tok.kind == TokenKind::Semicolon {
            last_semi_end = tok.end;
        }
    }
    &sql_prefix[last_semi_end..]
}

fn isolate_statement_bounds(
    tokens: &[SqlToken],
    sql_len: usize,
    cursor_byte: usize,
) -> (usize, usize) {
    let mut stmt_start = 0;
    let mut stmt_end = sql_len;
    for tok in tokens {
        if tok.kind == TokenKind::Semicolon {
            if tok.end <= cursor_byte {
                stmt_start = tok.end;
            } else if tok.start >= cursor_byte {
                stmt_end = tok.start;
                break;
            }
        }
    }
    (stmt_start, stmt_end)
}

fn is_sql_clause_keyword(upper: &str) -> bool {
    matches!(
        upper,
        "SELECT"
            | "FROM"
            | "WHERE"
            | "JOIN"
            | "INNER"
            | "LEFT"
            | "RIGHT"
            | "FULL"
            | "CROSS"
            | "OUTER"
            | "NATURAL"
            | "STRAIGHT_JOIN"
            | "ON"
            | "USING"
            | "GROUP"
            | "ORDER"
            | "BY"
            | "HAVING"
            | "LIMIT"
            | "OFFSET"
            | "FETCH"
            | "UNION"
            | "INTERSECT"
            | "EXCEPT"
            | "ALL"
            | "SET"
            | "VALUES"
            | "INTO"
            | "AS"
            | "AND"
            | "OR"
            | "NOT"
            | "IN"
            | "IS"
            | "NULL"
            | "LIKE"
            | "ILIKE"
            | "BETWEEN"
            | "EXISTS"
            | "CASE"
            | "WHEN"
            | "THEN"
            | "ELSE"
            | "END"
            | "FOR"
            | "LOCK"
            | "RETURNING"
            | "WINDOW"
            | "WITH"
            | "RECURSIVE"
            | "LATERAL"
            | "USE"
            | "FORCE"
            | "IGNORE"
            | "INDEX"
            | "KEY"
    )
}

#[derive(Debug, Clone)]
struct CteDef {
    name: String,
    columns: Vec<ColumnInfo>,
}

/// Computes matching parenthesis spans `(open_idx, close_idx_opt, open_byte, close_byte)` in `tokens`.
fn compute_paren_spans(
    tokens: &[SqlToken],
    stmt_end: usize,
) -> Vec<(usize, Option<usize>, usize, usize)> {
    let mut stack: Vec<(usize, usize)> = Vec::new();
    let mut spans = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.kind {
            TokenKind::LParen => stack.push((idx, tok.start)),
            TokenKind::RParen => {
                if let Some((open_idx, open_byte)) = stack.pop() {
                    spans.push((open_idx, Some(idx), open_byte, tok.end));
                }
            }
            _ => {}
        }
    }
    for (open_idx, open_byte) in stack {
        spans.push((open_idx, None, open_byte, stmt_end));
    }
    spans.sort_by_key(|s| s.0);
    spans
}

fn find_matching_rparen(tokens: &[SqlToken], open_idx: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, tok) in tokens.iter().enumerate().skip(open_idx) {
        match tok.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parses a qualified or unqualified table name starting at `idx`, returning
/// `(database, table, next_idx)`.
fn parse_table_ident(tokens: &[SqlToken], idx: usize) -> Option<(Option<String>, String, usize)> {
    let (w1, _, _) = tokens.get(idx)?.as_word()?;
    if tokens
        .get(idx + 1)
        .is_some_and(|t| t.kind == TokenKind::Dot)
        && let Some((w2, _, _)) = tokens.get(idx + 2).and_then(|t| t.as_word())
    {
        if tokens
            .get(idx + 3)
            .is_some_and(|t| t.kind == TokenKind::Dot)
            && let Some((w3, _, _)) = tokens.get(idx + 4).and_then(|t| t.as_word())
        {
            return Some((Some(w2.to_string()), w3.to_string(), idx + 5));
        }
        return Some((Some(w1.to_string()), w2.to_string(), idx + 3));
    }
    Some((None, w1.to_string(), idx + 1))
}

fn parse_optional_alias(tokens: &[SqlToken], idx: usize) -> (Option<String>, usize) {
    if let Some(tok) = tokens.get(idx) {
        if tok.is_unquoted_keyword("AS") {
            if let Some((al, quoted, _)) = tokens.get(idx + 1).and_then(|t| t.as_word())
                && (quoted || !is_sql_clause_keyword(&al.to_uppercase()))
            {
                return (Some(al.to_string()), idx + 2);
            }
            return (None, idx + 1);
        }
        if let Some((al, quoted, _)) = tok.as_word()
            && (quoted || !is_sql_clause_keyword(&al.to_uppercase()))
        {
            return (Some(al.to_string()), idx + 1);
        }
    }
    (None, idx)
}

fn find_schema<'a>(
    schemas: &'a HashMap<String, Arc<DatabaseSchema>>,
    db_name: &str,
) -> Option<&'a DatabaseSchema> {
    if let Some(s) = schemas.get(db_name) {
        return Some(s.as_ref());
    }
    schemas
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(db_name))
        .map(|(_, v)| v.as_ref())
}

fn find_table_in_schema<'a>(
    schema: &'a DatabaseSchema,
    table_name: &str,
) -> Option<&'a TableSchema> {
    schema
        .tables
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(table_name))
}

fn make_virtual_col(name: &str, data_type: &str) -> ColumnInfo {
    ColumnInfo {
        name: name.to_string(),
        data_type: data_type.to_string(),
        is_nullable: true,
        is_primary_key: false,
        default_value: None,
        extra: String::new(),
    }
}

/// Extracts top-level table references within `tokens` (stopping at nested parens),
/// resolving CTEs and derived subqueries recursively.
fn extract_table_refs_for_slice(
    tokens: &[SqlToken],
    paren_depth: usize,
    active_database: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
    ctes: &[CteDef],
) -> Vec<ResolvedTableRef> {
    let mut refs = Vec::new();
    let mut depth = 0usize;
    let mut in_from_list = false;
    let mut i = 0;

    while i < tokens.len() {
        let tok = &tokens[i];
        match tok.kind {
            TokenKind::LParen => {
                depth += 1;
                i += 1;
                continue;
            }
            TokenKind::RParen => {
                depth = depth.saturating_sub(1);
                in_from_list = false;
                i += 1;
                continue;
            }
            _ => {}
        }

        if depth != 0 {
            i += 1;
            continue;
        }

        let is_from_or_join = tok.is_unquoted_keyword("FROM")
            || tok.is_unquoted_keyword("JOIN")
            || tok.is_unquoted_keyword("STRAIGHT_JOIN")
            || tok.is_unquoted_keyword("UPDATE")
            || tok.is_unquoted_keyword("INTO");

        if is_from_or_join {
            in_from_list = tok.is_unquoted_keyword("FROM");
            i += 1;
            // Skip optional LATERAL / ONLY
            if tokens
                .get(i)
                .is_some_and(|t| t.is_unquoted_keyword("LATERAL"))
            {
                i += 1;
            }
        } else if in_from_list && tok.kind == TokenKind::Comma {
            i += 1;
        } else {
            if let Some((w, false, _)) = tok.as_word() {
                let up = w.to_uppercase();
                if matches!(
                    up.as_str(),
                    "WHERE"
                        | "GROUP"
                        | "ORDER"
                        | "HAVING"
                        | "LIMIT"
                        | "OFFSET"
                        | "UNION"
                        | "INTERSECT"
                        | "EXCEPT"
                        | "ON"
                        | "USING"
                        | "SET"
                        | "VALUES"
                        | "SELECT"
                        | "FOR"
                        | "RETURNING"
                        | "WINDOW"
                ) {
                    in_from_list = false;
                }
            }
            i += 1;
            continue;
        }

        // Now `i` points right after FROM/JOIN/UPDATE/INTO/comma
        if tokens.get(i).is_some_and(|t| t.kind == TokenKind::LParen) {
            // Derived table subquery: `(SELECT ...) [AS] alias`
            let close_opt = find_matching_rparen(tokens, i);
            let sub_end = close_opt.unwrap_or(tokens.len());
            let sub_tokens = &tokens[i + 1..sub_end];
            if let Some(close_idx) = close_opt {
                let (alias_opt, next_idx) = parse_optional_alias(tokens, close_idx + 1);
                if let Some(alias) = alias_opt {
                    let cols = infer_select_columns(sub_tokens, active_database, schemas, ctes);
                    refs.push(ResolvedTableRef {
                        database: None,
                        table: alias.clone(),
                        alias: Some(alias),
                        virtual_columns: Some(cols),
                        paren_depth,
                    });
                }
                i = next_idx;
            } else {
                i += 1;
            }
            continue;
        }

        if let Some((db_opt, tbl_name, after_ident)) = parse_table_ident(tokens, i) {
            let tbl_upper = tbl_name.to_uppercase();
            let quoted_tbl = tokens
                .get(i)
                .and_then(|t| t.as_word())
                .is_some_and(|(_, q, _)| q);
            if quoted_tbl || !is_sql_clause_keyword(&tbl_upper) {
                let (alias, next_idx) = parse_optional_alias(tokens, after_ident);
                let virtual_columns = if db_opt.is_none() {
                    ctes.iter()
                        .rev()
                        .find(|c| c.name.eq_ignore_ascii_case(&tbl_name))
                        .map(|c| c.columns.clone())
                } else {
                    None
                };
                refs.push(ResolvedTableRef {
                    database: db_opt,
                    table: tbl_name,
                    alias,
                    virtual_columns,
                    paren_depth,
                });
                i = next_idx;
                continue;
            }
        }
    }

    refs
}

/// Infers projected columns from a top-level `SELECT ... FROM ...` token slice.
fn infer_select_columns(
    tokens: &[SqlToken],
    active_database: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
    ctes: &[CteDef],
) -> Vec<ColumnInfo> {
    let mut depth = 0usize;
    let mut select_idx = None;
    let mut from_idx = None;
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => depth = depth.saturating_sub(1),
            _ if depth == 0 => {
                if select_idx.is_none() && tok.is_unquoted_keyword("SELECT") {
                    select_idx = Some(idx);
                } else if select_idx.is_some()
                    && (tok.is_unquoted_keyword("FROM")
                        || tok.is_unquoted_keyword("WHERE")
                        || tok.is_unquoted_keyword("UNION"))
                {
                    from_idx = Some(idx);
                    break;
                }
            }
            _ => {}
        }
    }

    let Some(s_idx) = select_idx else {
        return Vec::new();
    };
    let end_idx = from_idx.unwrap_or(tokens.len());
    let mut proj_start = s_idx + 1;
    if tokens
        .get(proj_start)
        .is_some_and(|t| t.is_unquoted_keyword("DISTINCT") || t.is_unquoted_keyword("ALL"))
    {
        proj_start += 1;
    }

    let local_refs = extract_table_refs_for_slice(tokens, 0, active_database, schemas, ctes);

    // Split projection items by top-level commas
    let mut item_ranges: Vec<(usize, usize)> = Vec::new();
    let mut item_start = proj_start;
    let mut d = 0usize;
    for (idx, tok) in tokens.iter().enumerate().take(end_idx).skip(proj_start) {
        match tok.kind {
            TokenKind::LParen => d += 1,
            TokenKind::RParen => d = d.saturating_sub(1),
            TokenKind::Comma if d == 0 => {
                if item_start < idx {
                    item_ranges.push((item_start, idx));
                }
                item_start = idx + 1;
            }
            _ => {}
        }
    }
    if item_start < end_idx {
        item_ranges.push((item_start, end_idx));
    }

    let mut cols = Vec::new();
    for (a, b) in item_ranges {
        let slice = &tokens[a..b];
        if slice.is_empty() {
            continue;
        }

        // `*`
        if slice.len() == 1 && matches!(&slice[0].kind, TokenKind::Operator) && false {
            // handled below via star check
        }
        let is_bare_star = slice.len() == 1
            && slice[0].kind == TokenKind::Operator
            && slice[0].start + 1 == slice[0].end;
        // Wait: Operator token could be `+`, `-`, `*`, etc.; check exact `*` via text? We don't have text on Operator,
        // so check `slice.len() == 1 && matches!(slice[0].kind, TokenKind::Operator)` only if no alias, or handle `alias.*`.
        // Even better: in `SELECT *`, `local_refs` expands! Let's check if there's an `AS alias` first.
        let mut as_pos = None;
        let mut d2 = 0usize;
        for (idx, t) in slice.iter().enumerate() {
            match t.kind {
                TokenKind::LParen => d2 += 1,
                TokenKind::RParen => d2 = d2.saturating_sub(1),
                _ if d2 == 0 && t.is_unquoted_keyword("AS") => {
                    as_pos = Some(idx);
                    break;
                }
                _ => {}
            }
        }

        if let Some(ap) = as_pos {
            if let Some((alias, _, _)) = slice.get(ap + 1).and_then(|t| t.as_word()) {
                cols.push(make_virtual_col(alias, "expr"));
                continue;
            }
        }

        // `alias.*` (Word Dot Operator)
        if slice.len() == 3
            && slice[1].kind == TokenKind::Dot
            && slice[2].kind == TokenKind::Operator
            && let Some((qual, _, _)) = slice[0].as_word()
        {
            for tr in &local_refs {
                let matches_ref = tr
                    .alias
                    .as_deref()
                    .is_some_and(|al| al.eq_ignore_ascii_case(qual))
                    || tr.table.eq_ignore_ascii_case(qual);
                if matches_ref {
                    append_columns_from_ref(tr, active_database, schemas, &mut cols);
                }
            }
            continue;
        }

        // Bare `*`
        if is_bare_star {
            for tr in &local_refs {
                append_columns_from_ref(tr, active_database, schemas, &mut cols);
            }
            continue;
        }

        // `t.col`
        if slice.len() == 3
            && slice[1].kind == TokenKind::Dot
            && let Some((qual, _, _)) = slice[0].as_word()
            && let Some((col_name, _, _)) = slice[2].as_word()
        {
            let dtype = lookup_column_type(qual, col_name, &local_refs, active_database, schemas)
                .unwrap_or_else(|| "expr".to_string());
            cols.push(make_virtual_col(col_name, &dtype));
            continue;
        }

        // `col` or `expr alias`
        if slice.len() == 1
            && let Some((col_name, _, _)) = slice[0].as_word()
        {
            let dtype = local_refs
                .iter()
                .find_map(|tr| lookup_column_type_in_ref(tr, col_name, active_database, schemas))
                .unwrap_or_else(|| "expr".to_string());
            cols.push(make_virtual_col(col_name, &dtype));
            continue;
        }

        // Trailing implicit alias: `expr alias`
        if slice.len() >= 2
            && let Some((alias, quoted, _)) = slice.last().and_then(|t| t.as_word())
            && (quoted || !is_sql_clause_keyword(&alias.to_uppercase()))
        {
            cols.push(make_virtual_col(alias, "expr"));
        }
    }

    cols
}

fn append_columns_from_ref(
    tr: &ResolvedTableRef,
    active_database: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
    out: &mut Vec<ColumnInfo>,
) {
    if let Some(vcols) = &tr.virtual_columns {
        out.extend(vcols.iter().cloned());
        return;
    }
    let db = tr.database.as_deref().unwrap_or(active_database);
    if let Some(schema) = find_schema(schemas, db)
        && let Some(t) = find_table_in_schema(schema, &tr.table)
    {
        out.extend(t.columns.iter().cloned());
    }
}

fn lookup_column_type_in_ref(
    tr: &ResolvedTableRef,
    col_name: &str,
    active_database: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
) -> Option<String> {
    if let Some(vcols) = &tr.virtual_columns {
        return vcols
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(col_name))
            .map(|c| c.data_type.clone());
    }
    let db = tr.database.as_deref().unwrap_or(active_database);
    let schema = find_schema(schemas, db)?;
    let t = find_table_in_schema(schema, &tr.table)?;
    t.columns
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(col_name))
        .map(|c| c.data_type.clone())
}

fn lookup_column_type(
    qual: &str,
    col_name: &str,
    refs: &[ResolvedTableRef],
    active_database: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
) -> Option<String> {
    for tr in refs {
        let matches_ref = tr
            .alias
            .as_deref()
            .is_some_and(|al| al.eq_ignore_ascii_case(qual))
            || tr.table.eq_ignore_ascii_case(qual);
        if matches_ref
            && let Some(dt) = lookup_column_type_in_ref(tr, col_name, active_database, schemas)
        {
            return Some(dt);
        }
    }
    None
}

/// Parses top-level `WITH [RECURSIVE] cte1 [(cols)] AS (...), cte2 AS (...)` definitions.
fn extract_ctes(
    tokens: &[SqlToken],
    stmt_end: usize,
    active_database: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
    cursor_byte: usize,
) -> Vec<CteDef> {
    let mut ctes = Vec::new();
    let Some(first) = tokens.first() else {
        return ctes;
    };
    if !first.is_unquoted_keyword("WITH") {
        return ctes;
    }

    let mut i = 1;
    let is_recursive = tokens
        .get(i)
        .is_some_and(|t| t.is_unquoted_keyword("RECURSIVE"));
    if is_recursive {
        i += 1;
    }

    while i < tokens.len() {
        let Some((cte_name, _, _)) = tokens.get(i).and_then(|t| t.as_word()) else {
            break;
        };
        if !tokens.get(i).is_some_and(|t| t.as_word().is_some()) {
            break;
        }
        i += 1;

        // Optional explicit column list `(col1, col2)`
        let mut explicit_cols: Option<Vec<ColumnInfo>> = None;
        if tokens.get(i).is_some_and(|t| t.kind == TokenKind::LParen) {
            if let Some(close_idx) = find_matching_rparen(tokens, i) {
                let mut cols = Vec::new();
                for tok in &tokens[i + 1..close_idx] {
                    if let Some((cname, _, _)) = tok.as_word() {
                        cols.push(make_virtual_col(cname, "cte"));
                    }
                }
                explicit_cols = Some(cols);
                i = close_idx + 1;
            } else {
                break;
            }
        }

        if !tokens.get(i).is_some_and(|t| t.is_unquoted_keyword("AS")) {
            break;
        }
        i += 1;

        if !tokens.get(i).is_some_and(|t| t.kind == TokenKind::LParen) {
            break;
        }
        let body_open_byte = tokens[i].start;
        let close_opt = find_matching_rparen(tokens, i);
        let body_end_idx = close_opt.unwrap_or(tokens.len());
        let body_close_byte = close_opt.map(|c| tokens[c].end).unwrap_or(stmt_end);
        let body_tokens = &tokens[i + 1..body_end_idx];

        let cols = explicit_cols
            .unwrap_or_else(|| infer_select_columns(body_tokens, active_database, schemas, &ctes));

        let cte_def = CteDef {
            name: cte_name.to_string(),
            columns: cols,
        };
        let cursor_inside_this_cte =
            cursor_byte >= body_open_byte && cursor_byte <= body_close_byte;
        ctes.push(cte_def);

        if cursor_inside_this_cte && !is_recursive {
            // Inside non-recursive CTE body, only prior CTEs are visible
            // (We keep it in the list only after checking, or pop the current one)
            // Actually, popping the last one if cursor is inside it prevents self-reference unless RECURSIVE.
            ctes.pop();
            break;
        }

        if let Some(close_idx) = close_opt {
            i = close_idx + 1;
            if tokens.get(i).is_some_and(|t| t.kind == TokenKind::Comma) {
                i += 1;
                continue;
            }
        }
        break;
    }

    ctes
}

/// Collects table references across all enclosing paren scopes containing `cursor_byte`,
/// ordered from innermost `paren_depth` to outermost (`0`).
fn collect_scoped_table_refs(
    tokens: &[SqlToken],
    stmt_end: usize,
    cursor_byte: usize,
    active_database: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
    ctes: &[CteDef],
) -> (Vec<ResolvedTableRef>, usize, usize) {
    let spans = compute_paren_spans(tokens, stmt_end);
    let mut enclosing: Vec<(usize, usize, usize)> = Vec::new();
    for (open_idx, close_opt, open_byte, close_byte) in &spans {
        if cursor_byte > *open_byte && cursor_byte <= *close_byte {
            let end_idx = close_opt.unwrap_or(tokens.len());
            enclosing.push((*open_idx + 1, end_idx, *open_byte));
        }
    }

    let mut all_refs = Vec::new();
    // Innermost scopes first
    for (depth_idx, (s_idx, e_idx, _)) in enclosing.iter().enumerate().rev() {
        let depth = depth_idx + 1;
        let slice = &tokens[*s_idx..*e_idx];
        let mut refs = extract_table_refs_for_slice(slice, depth, active_database, schemas, ctes);
        all_refs.append(&mut refs);
    }

    // Top-level scope (depth = 0)
    let mut top_refs = extract_table_refs_for_slice(tokens, 0, active_database, schemas, ctes);
    all_refs.append(&mut top_refs);

    let (active_scope_start_idx, active_scope_end_idx) = enclosing
        .last()
        .map(|(s, e, _)| (*s, *e))
        .unwrap_or((0, tokens.len()));

    (all_refs, active_scope_start_idx, active_scope_end_idx)
}

pub(crate) fn extract_active_table_refs(sql: &str, cursor_byte: usize) -> Vec<ResolvedTableRef> {
    let tokens: Vec<SqlToken> = tokenize_sql(sql)
        .into_iter()
        .filter(|t| !matches!(t.kind, TokenKind::Comment { .. }))
        .collect();
    let (stmt_start, stmt_end) = isolate_statement_bounds(&tokens, sql.len(), cursor_byte);
    let stmt_tokens: Vec<SqlToken> = tokens
        .into_iter()
        .filter(|t| t.start >= stmt_start && t.end <= stmt_end)
        .collect();
    let empty_schemas = HashMap::new();
    let ctes = extract_ctes(&stmt_tokens, stmt_end, "", &empty_schemas, cursor_byte);
    let (refs, _, _) = collect_scoped_table_refs(
        &stmt_tokens,
        stmt_end,
        cursor_byte,
        "",
        &empty_schemas,
        &ctes,
    );
    refs
}

#[derive(Debug, Clone)]
enum DotTarget {
    Qualified {
        qualifiers: Vec<String>,
        partial_unquoted: String,
        partial_quote: Option<char>,
        replace_bytes: usize,
    },
    Unqualified {
        partial_unquoted: String,
        partial_quote: Option<char>,
        replace_bytes: usize,
    },
}

/// Inspects tokens immediately before `cursor_byte` (within the current statement) to determine
/// whether the cursor is completing a dot-qualified chain or an unqualified token.
fn extract_dot_target(stmt_prefix: &str, stmt_start: usize, cursor_byte: usize) -> DotTarget {
    let tokens: Vec<SqlToken> = tokenize_sql(stmt_prefix)
        .into_iter()
        .filter(|t| !matches!(t.kind, TokenKind::Comment { .. }))
        .collect();

    let rel_cursor = cursor_byte.saturating_sub(stmt_start);
    let last_tok = tokens.last();

    // Check if cursor is touching the last token (no whitespace between last_tok.end and rel_cursor)
    let touching_last = last_tok.is_some_and(|t| t.end == rel_cursor);

    if touching_last && let Some(last) = last_tok {
        if last.kind == TokenKind::Dot {
            // Ends right at `.` (e.g. `mvi.` or `` `channelworks`.`miq_valuation_item`. ``)
            let quals = collect_qualifiers_before(&tokens, tokens.len() - 1);
            if !quals.is_empty() {
                return DotTarget::Qualified {
                    qualifiers: quals,
                    partial_unquoted: String::new(),
                    partial_quote: None,
                    replace_bytes: 0,
                };
            }
            return DotTarget::Unqualified {
                partial_unquoted: String::new(),
                partial_quote: None,
                replace_bytes: 0,
            };
        }

        if let Some((unq, _, qchar)) = last.as_word() {
            let replace_bytes = last.end - last.start;
            if tokens.len() >= 2 && tokens[tokens.len() - 2].kind == TokenKind::Dot {
                let quals = collect_qualifiers_before(&tokens, tokens.len() - 2);
                if !quals.is_empty() {
                    return DotTarget::Qualified {
                        qualifiers: quals,
                        partial_unquoted: unq.to_string(),
                        partial_quote: qchar,
                        replace_bytes,
                    };
                }
            }
            return DotTarget::Unqualified {
                partial_unquoted: unq.to_string(),
                partial_quote: qchar,
                replace_bytes,
            };
        }
    }

    DotTarget::Unqualified {
        partial_unquoted: String::new(),
        partial_quote: None,
        replace_bytes: 0,
    }
}

fn collect_qualifiers_before(tokens: &[SqlToken], dot_idx: usize) -> Vec<String> {
    if dot_idx == 0 {
        return Vec::new();
    }
    let Some((w1, _, _)) = tokens[dot_idx - 1].as_word() else {
        return Vec::new();
    };
    if dot_idx >= 3
        && tokens[dot_idx - 2].kind == TokenKind::Dot
        && let Some((w0, _, _)) = tokens[dot_idx - 3].as_word()
    {
        return vec![w0.to_string(), w1.to_string()];
    }
    vec![w1.to_string()]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SqlClause {
    FromOrJoin,
    On,
    SelectOrExpr,
    StartOrUnknown,
}

fn detect_clause_from_tokens(tokens_before_cursor: &[SqlToken], prefix_str: &str) -> SqlClause {
    let trimmed = prefix_str.trim_end();
    if trimmed.is_empty() {
        return SqlClause::StartOrUnknown;
    }
    if trimmed.ends_with(',') || trimmed.ends_with('(') || trimmed.ends_with('=') {
        return SqlClause::SelectOrExpr;
    }

    let words: Vec<String> = tokens_before_cursor
        .iter()
        .filter_map(|t| match &t.kind {
            TokenKind::Word {
                unquoted,
                quoted: false,
                ..
            } => Some(unquoted.to_uppercase()),
            _ => None,
        })
        .collect();

    if let Some(last) = words.last() {
        if matches!(
            last.as_str(),
            "FROM" | "JOIN" | "STRAIGHT_JOIN" | "INTO" | "UPDATE" | "TABLE"
        ) {
            return SqlClause::FromOrJoin;
        }
        if matches!(last.as_str(), "ON" | "USING") {
            return SqlClause::On;
        }
        if matches!(
            last.as_str(),
            "SELECT"
                | "DISTINCT"
                | "WHERE"
                | "AND"
                | "OR"
                | "HAVING"
                | "SET"
                | "BY"
                | "CASE"
                | "WHEN"
                | "THEN"
                | "ELSE"
        ) {
            return SqlClause::SelectOrExpr;
        }
    }

    for w in words.iter().rev() {
        match w.as_str() {
            "FROM" | "JOIN" | "STRAIGHT_JOIN" | "INTO" | "UPDATE" => {
                return SqlClause::StartOrUnknown;
            }
            "ON" => return SqlClause::On,
            "SELECT" | "WHERE" | "HAVING" | "SET" => return SqlClause::SelectOrExpr,
            _ => {}
        }
    }
    SqlClause::StartOrUnknown
}

fn format_ident_for_insert(name: &str, opening_quote: Option<char>, dialect: Dialect) -> String {
    if let Some(q) = opening_quote {
        let close = if q == '[' { ']' } else { q };
        let escaped = if q == '[' {
            name.to_string()
        } else {
            let q_str = q.to_string();
            name.replace(&q_str, &format!("{q_str}{q_str}"))
        };
        return format!("{q}{escaped}{close}");
    }

    let needs_quoting =
        name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if needs_quoting {
        let q = match dialect {
            Dialect::Postgres => '"',
            Dialect::MySql | Dialect::Sqlite => '`',
        };
        let q_str = q.to_string();
        let escaped = name.replace(&q_str, &format!("{q_str}{q_str}"));
        format!("{q}{escaped}{q}")
    } else {
        name.to_string()
    }
}

fn match_score(candidate: &str, query_lower: &str) -> Option<i32> {
    if query_lower.is_empty() {
        return Some(10);
    }
    let cand_lower = candidate.to_lowercase();
    if cand_lower == query_lower {
        return Some(130);
    }
    if cand_lower.starts_with(query_lower) {
        return Some(100);
    }

    // CamelCase initials match (e.g. `vid` -> `valuationId`)
    let initials: String = candidate
        .char_indices()
        .filter_map(|(idx, ch)| {
            if idx == 0 || ch.is_uppercase() {
                Some(ch.to_ascii_lowercase())
            } else {
                None
            }
        })
        .collect();
    if initials.starts_with(query_lower) {
        return Some(75);
    }

    // Snake-case or camelCase word-boundary match
    if cand_lower.contains(&format!("_{query_lower}")) {
        return Some(65);
    }
    for (idx, ch) in candidate.char_indices() {
        if ch.is_uppercase() && idx > 0 && cand_lower[idx..].starts_with(query_lower) {
            return Some(65);
        }
    }

    if cand_lower.contains(query_lower) {
        return Some(35);
    }

    // Ordered fuzzy subsequence match
    let mut q_chars = query_lower.chars();
    let mut cur = q_chars.next();
    for ch in cand_lower.chars() {
        if let Some(target) = cur
            && ch == target
        {
            cur = q_chars.next();
            if cur.is_none() {
                return Some(20);
            }
        }
    }

    None
}

fn table_has_fk_on(table: &TableSchema, col_name: &str) -> bool {
    table
        .foreign_keys
        .iter()
        .any(|fk| fk.column_name.eq_ignore_ascii_case(col_name))
}

fn record_missing_db(
    missing_databases: &mut Vec<String>,
    db_name: &str,
    schemas: &HashMap<String, Arc<DatabaseSchema>>,
    databases: &[String],
) {
    if find_schema(schemas, db_name).is_some() {
        return;
    }
    if let Some(canonical) = databases.iter().find(|d| d.eq_ignore_ascii_case(db_name))
        && !missing_databases
            .iter()
            .any(|d| d.eq_ignore_ascii_case(canonical))
    {
        missing_databases.push(canonical.clone());
    }
}

struct ColumnInsertCtx<'a> {
    partial_lower: &'a str,
    partial_quote: Option<char>,
    replace_bytes: usize,
    dialect: Dialect,
}

fn push_table_columns(
    scored: &mut Vec<(i32, usize, CompletionItem)>,
    columns: &[ColumnInfo],
    table_opt: Option<&TableSchema>,
    source_label: &str,
    insert: &ColumnInsertCtx<'_>,
    base_bonus: i32,
) {
    for (ord, c) in columns.iter().enumerate() {
        if let Some(m_score) = match_score(&c.name, insert.partial_lower) {
            let is_fk = table_opt.is_some_and(|t| table_has_fk_on(t, &c.name));
            let pk_bonus = if insert.partial_lower.is_empty() && c.is_primary_key {
                5
            } else {
                0
            };
            let null_label = if c.is_nullable { "NULL" } else { "NOT NULL" };
            scored.push((
                m_score + base_bonus + pk_bonus,
                ord,
                CompletionItem {
                    label: c.name.clone(),
                    insert_text: format_ident_for_insert(
                        &c.name,
                        insert.partial_quote,
                        insert.dialect,
                    ),
                    replace_bytes: insert.replace_bytes,
                    detail: format!(
                        "{}.{} ({}, {})",
                        source_label, c.name, c.data_type, null_label
                    ),
                    type_hint: c.data_type.clone(),
                    source_label: source_label.to_string(),
                    is_pk: c.is_primary_key,
                    is_fk,
                    is_nullable: c.is_nullable,
                    kind: CompletionKind::Column,
                },
            ));
        }
    }
}

/// Computes full Workbench/IDE-grade completions using the entire SQL buffer, cursor byte offset,
/// multi-database schemas, CTEs, derived subqueries, and dialect-aware quoting.
pub fn compute_completions(ctx: &CompletionContext<'_>) -> CompletionResult {
    let cursor_byte = ctx.cursor_byte.min(ctx.full_sql.len());
    let all_tokens = tokenize_sql(ctx.full_sql);

    if cursor_inside_string_or_comment(&all_tokens, cursor_byte) && !ctx.manual_trigger {
        return CompletionResult::default();
    }

    let tokens: Vec<SqlToken> = all_tokens
        .into_iter()
        .filter(|t| !matches!(t.kind, TokenKind::Comment { .. }))
        .collect();

    let (stmt_start, stmt_end) = isolate_statement_bounds(&tokens, ctx.full_sql.len(), cursor_byte);
    let stmt_tokens: Vec<SqlToken> = tokens
        .into_iter()
        .filter(|t| t.start >= stmt_start && t.end <= stmt_end)
        .collect();

    let ctes = extract_ctes(
        &stmt_tokens,
        stmt_end,
        ctx.active_database,
        ctx.schemas,
        cursor_byte,
    );
    let (table_refs, scope_start_idx, scope_end_idx) = collect_scoped_table_refs(
        &stmt_tokens,
        stmt_end,
        cursor_byte,
        ctx.active_database,
        ctx.schemas,
        &ctes,
    );

    let stmt_prefix = &ctx.full_sql[stmt_start..cursor_byte];
    let dot_target = extract_dot_target(stmt_prefix, stmt_start, cursor_byte);
    let mut missing_databases = Vec::new();

    let scope_tokens_before_cursor: Vec<SqlToken> = stmt_tokens[scope_start_idx..scope_end_idx]
        .iter()
        .filter(|t| t.end <= cursor_byte)
        .cloned()
        .collect();
    let clause = detect_clause_from_tokens(&scope_tokens_before_cursor, stmt_prefix);

    match dot_target {
        DotTarget::Qualified {
            qualifiers,
            partial_unquoted,
            partial_quote,
            replace_bytes,
        } => {
            let partial_lower = partial_unquoted.to_lowercase();
            let col_insert = ColumnInsertCtx {
                partial_lower: &partial_lower,
                partial_quote,
                replace_bytes,
                dialect: ctx.dialect,
            };
            let mut scored: Vec<(i32, usize, CompletionItem)> = Vec::new();

            if qualifiers.len() >= 2 {
                let db_q = &qualifiers[qualifiers.len() - 2];
                let tbl_q = &qualifiers[qualifiers.len() - 1];
                if let Some(schema) = find_schema(ctx.schemas, db_q) {
                    if let Some(t) = find_table_in_schema(schema, tbl_q) {
                        push_table_columns(
                            &mut scored,
                            &t.columns,
                            Some(t),
                            &t.name,
                            &col_insert,
                            50,
                        );
                    }
                } else {
                    record_missing_db(&mut missing_databases, db_q, ctx.schemas, ctx.databases);
                }
            } else if let Some(qual) = qualifiers.first() {
                // 1. Check table_refs in scope (already ordered innermost to outermost)
                let mut matched_scope_ref = false;
                for tr in &table_refs {
                    let alias_match = tr
                        .alias
                        .as_deref()
                        .is_some_and(|a| a.eq_ignore_ascii_case(qual));
                    if alias_match || tr.table.eq_ignore_ascii_case(qual) {
                        matched_scope_ref = true;
                        if let Some(vcols) = &tr.virtual_columns {
                            let src = tr.alias.as_deref().unwrap_or(&tr.table);
                            push_table_columns(&mut scored, vcols, None, src, &col_insert, 60);
                        } else {
                            let target_db = tr.database.as_deref().unwrap_or(ctx.active_database);
                            if let Some(schema) = find_schema(ctx.schemas, target_db) {
                                if let Some(t) = find_table_in_schema(schema, &tr.table) {
                                    push_table_columns(
                                        &mut scored,
                                        &t.columns,
                                        Some(t),
                                        &t.name,
                                        &col_insert,
                                        60,
                                    );
                                }
                            } else if let Some(explicit_db) = &tr.database {
                                record_missing_db(
                                    &mut missing_databases,
                                    explicit_db,
                                    ctx.schemas,
                                    ctx.databases,
                                );
                            }
                        }
                    }
                }

                // 2. Check if `qual` is a database name (in FROM/JOIN or when no table_ref matched)
                let is_known_db = find_schema(ctx.schemas, qual).is_some()
                    || ctx.databases.iter().any(|d| d.eq_ignore_ascii_case(qual));
                if is_known_db && (clause == SqlClause::FromOrJoin || !matched_scope_ref) {
                    if let Some(db_schema) = find_schema(ctx.schemas, qual) {
                        let db_bonus = if clause == SqlClause::FromOrJoin {
                            80
                        } else {
                            40
                        };
                        for (ord, t) in db_schema.tables.iter().enumerate() {
                            if let Some(m_score) = match_score(&t.name, &partial_lower) {
                                scored.push((
                                    m_score + db_bonus,
                                    ord,
                                    CompletionItem {
                                        label: t.name.clone(),
                                        insert_text: format_ident_for_insert(
                                            &t.name,
                                            partial_quote,
                                            ctx.dialect,
                                        ),
                                        replace_bytes,
                                        detail: format!("Table (~{} rows)", t.approx_rows),
                                        type_hint: t.table_type.clone(),
                                        source_label: db_schema.name.clone(),
                                        is_pk: false,
                                        is_fk: false,
                                        is_nullable: false,
                                        kind: CompletionKind::Table,
                                    },
                                ));
                            }
                        }
                    } else {
                        record_missing_db(&mut missing_databases, qual, ctx.schemas, ctx.databases);
                    }
                }

                // 3. Fallback: match `qual` directly against table names in active_database
                if scored.is_empty()
                    && let Some(active_schema) = find_schema(ctx.schemas, ctx.active_database)
                    && let Some(t) = find_table_in_schema(active_schema, qual)
                {
                    push_table_columns(&mut scored, &t.columns, Some(t), &t.name, &col_insert, 30);
                }
            }

            if partial_lower.is_empty() {
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            } else {
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.label.cmp(&b.2.label)));
            }

            let mut seen = HashSet::new();
            let mut items = Vec::with_capacity(ctx.max_items);
            for (_, _, item) in scored {
                let key = (item.kind.badge(), item.label.to_lowercase());
                if seen.insert(key) {
                    items.push(item);
                    if items.len() >= ctx.max_items {
                        break;
                    }
                }
            }

            CompletionResult {
                token_prefix: partial_unquoted,
                items,
                missing_databases,
                auto_trigger: true,
            }
        }

        DotTarget::Unqualified {
            partial_unquoted,
            partial_quote,
            replace_bytes,
        } => {
            let auto_trigger = !partial_unquoted.is_empty();
            if !auto_trigger && !ctx.manual_trigger && clause == SqlClause::StartOrUnknown {
                return CompletionResult::default();
            }

            // Trigger lazy loading for any explicit `db.table` referenced in scope
            if matches!(clause, SqlClause::SelectOrExpr | SqlClause::On) {
                for tr in &table_refs {
                    if let Some(explicit_db) = &tr.database {
                        record_missing_db(
                            &mut missing_databases,
                            explicit_db,
                            ctx.schemas,
                            ctx.databases,
                        );
                    }
                }
            }

            let partial_lower = partial_unquoted.to_lowercase();
            let mut scored: Vec<(i32, CompletionItem)> = Vec::new();
            let active_schema = find_schema(ctx.schemas, ctx.active_database);

            // 1. CTEs in scope
            for cte in &ctes {
                if let Some(m_score) = match_score(&cte.name, &partial_lower) {
                    let bonus = if clause == SqlClause::FromOrJoin {
                        75
                    } else {
                        15
                    };
                    scored.push((
                        m_score + bonus,
                        CompletionItem {
                            label: cte.name.clone(),
                            insert_text: format_ident_for_insert(
                                &cte.name,
                                partial_quote,
                                ctx.dialect,
                            ),
                            replace_bytes,
                            detail: format!("CTE ({} columns)", cte.columns.len()),
                            type_hint: "CTE".to_string(),
                            source_label: "WITH".to_string(),
                            is_pk: false,
                            is_fk: false,
                            is_nullable: false,
                            kind: CompletionKind::Cte,
                        },
                    ));
                }
            }

            // 2. Foreign Key JOIN snippets when typing JOIN
            let last_kw_is_join = scope_tokens_before_cursor
                .last()
                .is_some_and(|t| t.is_unquoted_keyword("JOIN"));
            let in_join_ctx = last_kw_is_join
                || (!partial_lower.is_empty() && "join".starts_with(&partial_lower));
            if in_join_ctx && let Some(db) = active_schema {
                for t in &db.tables {
                    let t_in_scope = table_refs
                        .iter()
                        .any(|r| r.table.eq_ignore_ascii_case(&t.name));
                    for fk in &t.foreign_keys {
                        let snippet = if last_kw_is_join {
                            format!(
                                "{} ON {}.{} = {}.{}",
                                fk.referenced_table,
                                t.name,
                                fk.column_name,
                                fk.referenced_table,
                                fk.referenced_column
                            )
                        } else {
                            format!(
                                "JOIN {} ON {}.{} = {}.{}",
                                fk.referenced_table,
                                t.name,
                                fk.column_name,
                                fk.referenced_table,
                                fk.referenced_column
                            )
                        };
                        let bonus = if t_in_scope { 145 } else { 85 };
                        scored.push((
                            bonus,
                            CompletionItem {
                                label: snippet.clone(),
                                insert_text: snippet,
                                replace_bytes,
                                detail: format!("FK {}", fk.constraint_name),
                                type_hint: "JOIN".to_string(),
                                source_label: t.name.clone(),
                                is_pk: false,
                                is_fk: true,
                                is_nullable: false,
                                kind: CompletionKind::ForeignKeyJoin,
                            },
                        ));
                    }
                }
            }

            // 3. ON conditions between tables in scope
            if clause == SqlClause::On && !table_refs.is_empty() {
                for tr in &table_refs {
                    let target_db = tr.database.as_deref().unwrap_or(ctx.active_database);
                    if let Some(db) = find_schema(ctx.schemas, target_db)
                        && let Some(t) = find_table_in_schema(db, &tr.table)
                    {
                        let lhs = tr.alias.as_deref().unwrap_or(&t.name);
                        for fk in &t.foreign_keys {
                            let rhs_ref = table_refs
                                .iter()
                                .find(|r| r.table.eq_ignore_ascii_case(&fk.referenced_table));
                            let rhs = rhs_ref
                                .and_then(|r| r.alias.as_deref())
                                .unwrap_or(&fk.referenced_table);
                            let cond = format!(
                                "{lhs}.{} = {rhs}.{}",
                                fk.column_name, fk.referenced_column
                            );
                            if partial_lower.is_empty()
                                || match_score(&cond, &partial_lower).is_some()
                            {
                                scored.push((
                                    150,
                                    CompletionItem {
                                        label: cond.clone(),
                                        insert_text: cond,
                                        replace_bytes,
                                        detail: format!("FK {}", fk.constraint_name),
                                        type_hint: "ON".to_string(),
                                        source_label: t.name.clone(),
                                        is_pk: false,
                                        is_fk: true,
                                        is_nullable: false,
                                        kind: CompletionKind::ForeignKeyJoin,
                                    },
                                ));
                            }
                        }
                    }
                }
            }

            // 4. Databases in FROM / JOIN
            if clause == SqlClause::FromOrJoin {
                for db_name in ctx.databases {
                    if let Some(m_score) = match_score(db_name, &partial_lower) {
                        scored.push((
                            m_score + 45,
                            CompletionItem {
                                label: db_name.clone(),
                                insert_text: format_ident_for_insert(
                                    db_name,
                                    partial_quote,
                                    ctx.dialect,
                                ),
                                replace_bytes,
                                detail: format!("Database `{db_name}`"),
                                type_hint: "SCHEMA".to_string(),
                                source_label: String::new(),
                                is_pk: false,
                                is_fk: false,
                                is_nullable: false,
                                kind: CompletionKind::Database,
                            },
                        ));
                    }
                }
            }

            // 5. Tables from active database
            if let Some(db) = active_schema {
                let table_bonus = match clause {
                    SqlClause::FromOrJoin => 60,
                    SqlClause::StartOrUnknown => 20,
                    _ => -10,
                };
                for t in &db.tables {
                    if let Some(m_score) = match_score(&t.name, &partial_lower) {
                        scored.push((
                            m_score + table_bonus,
                            CompletionItem {
                                label: t.name.clone(),
                                insert_text: format_ident_for_insert(
                                    &t.name,
                                    partial_quote,
                                    ctx.dialect,
                                ),
                                replace_bytes,
                                detail: format!("Table (~{} rows)", t.approx_rows),
                                type_hint: t.table_type.clone(),
                                source_label: db.name.clone(),
                                is_pk: false,
                                is_fk: false,
                                is_nullable: false,
                                kind: CompletionKind::Table,
                            },
                        ));
                    }
                }
            }

            // 6. Columns from in-scope tables/CTEs/subqueries, then other tables
            if clause != SqlClause::FromOrJoin {
                let col_clause_bonus = match clause {
                    SqlClause::SelectOrExpr | SqlClause::On => 35,
                    _ => 0,
                };
                let mut scope_covered_tables: HashSet<String> = HashSet::new();

                for tr in &table_refs {
                    let src = tr.alias.as_deref().unwrap_or(&tr.table);
                    if let Some(vcols) = &tr.virtual_columns {
                        for c in vcols {
                            if let Some(m_score) = match_score(&c.name, &partial_lower) {
                                scored.push((
                                    m_score + col_clause_bonus + 65,
                                    CompletionItem {
                                        label: c.name.clone(),
                                        insert_text: format_ident_for_insert(
                                            &c.name,
                                            partial_quote,
                                            ctx.dialect,
                                        ),
                                        replace_bytes,
                                        detail: format!("{src}.{} ({})", c.name, c.data_type),
                                        type_hint: c.data_type.clone(),
                                        source_label: src.to_string(),
                                        is_pk: c.is_primary_key,
                                        is_fk: false,
                                        is_nullable: c.is_nullable,
                                        kind: CompletionKind::Column,
                                    },
                                ));
                            }
                        }
                    } else {
                        let target_db = tr.database.as_deref().unwrap_or(ctx.active_database);
                        if let Some(db) = find_schema(ctx.schemas, target_db)
                            && let Some(t) = find_table_in_schema(db, &tr.table)
                        {
                            scope_covered_tables.insert(t.name.to_lowercase());
                            let use_alias_prefix = table_refs.len() > 1 && tr.alias.is_some();
                            for c in &t.columns {
                                if let Some(m_score) = match_score(&c.name, &partial_lower) {
                                    let is_fk = table_has_fk_on(t, &c.name);
                                    let ident = format_ident_for_insert(
                                        &c.name,
                                        partial_quote,
                                        ctx.dialect,
                                    );
                                    let (label, insert_text) = if use_alias_prefix {
                                        let al = tr.alias.as_ref().unwrap();
                                        (format!("{al}.{}", c.name), format!("{al}.{ident}"))
                                    } else {
                                        (c.name.clone(), ident)
                                    };
                                    scored.push((
                                        m_score + col_clause_bonus + 55,
                                        CompletionItem {
                                            label,
                                            insert_text,
                                            replace_bytes,
                                            detail: format!(
                                                "{}.{} ({})",
                                                t.name, c.name, c.data_type
                                            ),
                                            type_hint: c.data_type.clone(),
                                            source_label: t.name.clone(),
                                            is_pk: c.is_primary_key,
                                            is_fk,
                                            is_nullable: c.is_nullable,
                                            kind: CompletionKind::Column,
                                        },
                                    ));
                                }
                            }
                        }
                    }
                }

                if let Some(db) = active_schema {
                    for t in &db.tables {
                        if scope_covered_tables.contains(&t.name.to_lowercase()) {
                            continue;
                        }
                        for c in &t.columns {
                            if let Some(m_score) = match_score(&c.name, &partial_lower) {
                                let is_fk = table_has_fk_on(t, &c.name);
                                scored.push((
                                    m_score + col_clause_bonus - 15,
                                    CompletionItem {
                                        label: c.name.clone(),
                                        insert_text: format_ident_for_insert(
                                            &c.name,
                                            partial_quote,
                                            ctx.dialect,
                                        ),
                                        replace_bytes,
                                        detail: format!("{}.{} ({})", t.name, c.name, c.data_type),
                                        type_hint: c.data_type.clone(),
                                        source_label: t.name.clone(),
                                        is_pk: c.is_primary_key,
                                        is_fk,
                                        is_nullable: c.is_nullable,
                                        kind: CompletionKind::Column,
                                    },
                                ));
                            }
                        }
                    }
                }
            }

            // 7. SQL Keywords & Functions
            if !partial_unquoted.is_empty() || ctx.manual_trigger {
                let keywords = [
                    ("SELECT", "Query columns"),
                    ("FROM", "Target table"),
                    ("WHERE", "Filter rows"),
                    ("JOIN", "Inner join table"),
                    ("LEFT JOIN", "Left outer join"),
                    ("INNER JOIN", "Inner join table"),
                    ("ON", "Join condition"),
                    ("AND", "Logical AND"),
                    ("OR", "Logical OR"),
                    ("GROUP BY", "Aggregate grouping"),
                    ("ORDER BY", "Sort result set"),
                    ("HAVING", "Filter aggregates"),
                    ("LIMIT", "Restrict row count"),
                    ("INSERT INTO", "Insert rows"),
                    ("UPDATE", "Modify rows"),
                    ("DELETE FROM", "Remove rows"),
                    ("WITH", "Common Table Expression"),
                    ("EXPLAIN", "Inspect query execution plan"),
                    ("SHOW CREATE TABLE", "Inspect table DDL"),
                    ("COUNT(*)", "Aggregate row count"),
                    ("SUM()", "Sum numeric expression"),
                    ("AVG()", "Average numeric expression"),
                    ("ROUND()", "Round decimal"),
                    ("COALESCE()", "Fallback on NULL"),
                ];
                let kw_bonus = match clause {
                    SqlClause::StartOrUnknown => 25,
                    SqlClause::SelectOrExpr => 5,
                    _ => -10,
                };
                for (kw, desc) in keywords {
                    if let Some(m_score) = match_score(kw, &partial_lower)
                        && (kw.len() > partial_unquoted.len()
                            || !kw.eq_ignore_ascii_case(&partial_unquoted))
                    {
                        let is_fn = kw.contains('(');
                        scored.push((
                            m_score + kw_bonus,
                            CompletionItem {
                                label: kw.to_string(),
                                insert_text: kw.to_string(),
                                replace_bytes,
                                detail: desc.to_string(),
                                type_hint: if is_fn { "FN" } else { "KW" }.to_string(),
                                source_label: String::new(),
                                is_pk: false,
                                is_fk: false,
                                is_nullable: false,
                                kind: if is_fn {
                                    CompletionKind::Function
                                } else {
                                    CompletionKind::Keyword
                                },
                            },
                        ));
                    }
                }
            }

            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
            let mut seen = HashSet::new();
            let mut items = Vec::with_capacity(ctx.max_items);
            for (_, item) in scored {
                let key = (item.kind.badge(), item.label.to_lowercase());
                if seen.insert(key) {
                    items.push(item);
                    if items.len() >= ctx.max_items {
                        break;
                    }
                }
            }

            CompletionResult {
                token_prefix: partial_unquoted,
                items,
                missing_databases,
                auto_trigger,
            }
        }
    }
}

/// Backwards-compatible wrapper used by existing callers and tests.
#[cfg_attr(not(test), allow(dead_code))]
pub fn compute_local_completions(
    sql_prefix: &str,
    schema: Option<&DatabaseSchema>,
    max_items: usize,
) -> (String, Vec<CompletionItem>) {
    let mut schemas = HashMap::new();
    let mut active_db = "";
    let mut dbs = Vec::new();
    if let Some(s) = schema {
        active_db = s.name.as_str();
        dbs.push(s.name.clone());
        schemas.insert(s.name.clone(), Arc::new(s.clone()));
    }
    let ctx = CompletionContext {
        full_sql: sql_prefix,
        cursor_byte: sql_prefix.len(),
        active_database: active_db,
        schemas: &schemas,
        databases: &dbs,
        dialect: Dialect::MySql,
        max_items,
        manual_trigger: true,
    };
    let res = compute_completions(&ctx);
    (res.token_prefix, res.items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ForeignKeyInfo;
    use crate::demo::build_demo_schema;
    use crate::syntax::replace_at_cursor;

    fn sample_channelworks_schema() -> DatabaseSchema {
        DatabaseSchema {
            name: "channelworks".to_string(),
            tables: vec![TableSchema {
                name: "miq_valuation_item".to_string(),
                table_type: "BASE TABLE".to_string(),
                engine: "InnoDB".to_string(),
                approx_rows: 1200,
                columns: vec![
                    ColumnInfo {
                        name: "id".to_string(),
                        data_type: "bigint".to_string(),
                        is_nullable: false,
                        is_primary_key: true,
                        default_value: None,
                        extra: "auto_increment".to_string(),
                    },
                    ColumnInfo {
                        name: "valuationId".to_string(),
                        data_type: "bigint".to_string(),
                        is_nullable: false,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                    ColumnInfo {
                        name: "sku_code".to_string(),
                        data_type: "varchar(64)".to_string(),
                        is_nullable: true,
                        is_primary_key: false,
                        default_value: None,
                        extra: String::new(),
                    },
                ],
                foreign_keys: vec![ForeignKeyInfo {
                    constraint_name: "fk_mvi_val".to_string(),
                    column_name: "valuationId".to_string(),
                    referenced_table: "miq_valuation".to_string(),
                    referenced_column: "id".to_string(),
                }],
                indexes: Vec::new(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn test_screenshot_qualified_backtick_table_alias() {
        let cw = sample_channelworks_schema();
        let mut schemas = HashMap::new();
        schemas.insert("channelworks".to_string(), Arc::new(cw));
        let dbs = vec!["channelworks".to_string(), "other_db".to_string()];

        // Works both when channelworks is active AND when another DB is active
        for active_db in ["channelworks", "other_db"] {
            let sql = "SELECT * FROM `channelworks`.`miq_valuation_item` mvi LIMIT 100 where mvi.";
            let res = compute_completions(&CompletionContext {
                full_sql: sql,
                cursor_byte: sql.len(),
                active_database: active_db,
                schemas: &schemas,
                databases: &dbs,
                dialect: Dialect::MySql,
                max_items: 50,
                manual_trigger: false,
            });
            assert!(res.auto_trigger);
            assert!(res.missing_databases.is_empty());
            let labels: Vec<&str> = res.items.iter().map(|i| i.label.as_str()).collect();
            assert_eq!(labels, vec!["id", "valuationId", "sku_code"]);
            assert!(res.items[0].is_pk);
            assert!(res.items[1].is_fk);
            assert_eq!(res.items[0].replace_bytes, 0);
        }
    }

    #[test]
    fn test_lazy_load_missing_database() {
        let schemas = HashMap::new();
        let dbs = vec!["channelworks".to_string()];
        let sql = "SELECT * FROM `channelworks`.`miq_valuation_item` mvi WHERE mvi.";
        let res = compute_completions(&CompletionContext {
            full_sql: sql,
            cursor_byte: sql.len(),
            active_database: "other_db",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        assert!(res.auto_trigger);
        assert_eq!(res.missing_databases, vec!["channelworks".to_string()]);
    }

    #[test]
    fn test_forward_looking_alias_before_from() {
        let cw = sample_channelworks_schema();
        let mut schemas = HashMap::new();
        schemas.insert("channelworks".to_string(), Arc::new(cw));
        let dbs = vec!["channelworks".to_string()];

        let sql = "SELECT mvi. FROM `channelworks`.`miq_valuation_item` mvi";
        let cursor = "SELECT mvi.".len();
        let res = compute_completions(&CompletionContext {
            full_sql: sql,
            cursor_byte: cursor,
            active_database: "channelworks",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        assert!(res.items.iter().any(|i| i.label == "valuationId"));
    }

    #[test]
    fn test_db_dot_and_three_part_qualified_and_replace_at_cursor() {
        let cw = sample_channelworks_schema();
        let mut schemas = HashMap::new();
        schemas.insert("channelworks".to_string(), Arc::new(cw));
        let dbs = vec!["channelworks".to_string()];

        // db. -> tables
        let sql_db = "SELECT * FROM `channelworks`.";
        let res_db = compute_completions(&CompletionContext {
            full_sql: sql_db,
            cursor_byte: sql_db.len(),
            active_database: "other",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        assert!(
            res_db
                .items
                .iter()
                .any(|i| i.label == "miq_valuation_item" && i.kind == CompletionKind::Table)
        );

        // db.table. -> columns
        let sql_3part = "SELECT `channelworks`.`miq_valuation_item`.";
        let res_3 = compute_completions(&CompletionContext {
            full_sql: sql_3part,
            cursor_byte: sql_3part.len(),
            active_database: "other",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        assert!(res_3.items.iter().any(|i| i.label == "valuationId"));

        // Exact replacement without duplicating `mvi.`
        let mut sql_edit =
            "SELECT * FROM `channelworks`.`miq_valuation_item` mvi WHERE mvi.`val".to_string();
        let res_edit = compute_completions(&CompletionContext {
            full_sql: &sql_edit,
            cursor_byte: sql_edit.len(),
            active_database: "channelworks",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        let item = res_edit
            .items
            .iter()
            .find(|i| i.label == "valuationId")
            .unwrap();
        assert_eq!(item.insert_text, "`valuationId`");
        assert_eq!(item.replace_bytes, 4);
        let cursor_chars = sql_edit.chars().count();
        replace_at_cursor(
            &mut sql_edit,
            cursor_chars,
            item.replace_bytes,
            &item.insert_text,
        );
        assert_eq!(
            sql_edit,
            "SELECT * FROM `channelworks`.`miq_valuation_item` mvi WHERE mvi.`valuationId`"
        );
    }

    #[test]
    fn test_camelcase_cte_subquery_comments_and_multistmt() {
        let schema = build_demo_schema("ecommerce_prod");
        let mut schemas = HashMap::new();
        schemas.insert("ecommerce_prod".to_string(), Arc::new(schema));
        let dbs = vec!["ecommerce_prod".to_string()];

        // CTE with inferred columns
        let cte_sql = "WITH active_orders AS (SELECT id, user_id, total_cents AS total FROM orders) SELECT ao. FROM active_orders ao";
        let res_cte = compute_completions(&CompletionContext {
            full_sql: cte_sql,
            cursor_byte: "WITH active_orders AS (SELECT id, user_id, total_cents AS total FROM orders) SELECT ao.".len(),
            active_database: "ecommerce_prod",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        let cte_cols: Vec<&str> = res_cte.items.iter().map(|i| i.label.as_str()).collect();
        assert!(
            cte_cols.contains(&"id")
                && cte_cols.contains(&"user_id")
                && cte_cols.contains(&"total")
        );

        // Explicit CTE columns + SELECT * CTE
        let cte_exp = "WITH x(a, b) AS (SELECT 1, 2) SELECT x. FROM x";
        let res_exp = compute_completions(&CompletionContext {
            full_sql: cte_exp,
            cursor_byte: "WITH x(a, b) AS (SELECT 1, 2) SELECT x.".len(),
            active_database: "ecommerce_prod",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        assert_eq!(
            res_exp
                .items
                .iter()
                .map(|i| i.label.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b"]
        );

        // Derived subquery
        let sub_sql = "SELECT sub. FROM (SELECT id, email AS contact FROM users) sub";
        let res_sub = compute_completions(&CompletionContext {
            full_sql: sub_sql,
            cursor_byte: "SELECT sub.".len(),
            active_database: "ecommerce_prod",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        let sub_cols: Vec<&str> = res_sub.items.iter().map(|i| i.label.as_str()).collect();
        assert!(sub_cols.contains(&"id") && sub_cols.contains(&"contact"));

        // Inside string or comment -> empty when not manual_trigger
        let str_sql = "SELECT 'mvi.'";
        let res_str = compute_completions(&CompletionContext {
            full_sql: str_sql,
            cursor_byte: str_sql.len() - 1,
            active_database: "ecommerce_prod",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        assert!(res_str.items.is_empty());

        // Commented-out FROM does not pollute scope + multi-statement isolation
        let multi = "-- FROM fake f\nSELECT * FROM users u; SELECT * FROM orders o WHERE o.";
        let res_multi = compute_completions(&CompletionContext {
            full_sql: multi,
            cursor_byte: multi.len(),
            active_database: "ecommerce_prod",
            schemas: &schemas,
            databases: &dbs,
            dialect: Dialect::MySql,
            max_items: 50,
            manual_trigger: false,
        });
        assert!(res_multi.items.iter().any(|i| i.label == "status"));
        assert!(!res_multi.items.iter().any(|i| i.label == "email"));
    }
}
