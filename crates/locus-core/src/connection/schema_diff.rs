//! "Compare structure": pure comparison of two database schemas, including
//! columns (type, NULL, primary key, default, auto increment), indexes, foreign
//! keys and CHECK constraints.
//!
//! Names match without regard to case (MySQL on Windows folds them, Postgres
//! does not); types and expressions match without regard to case and spacing.
//! Engine-generated names for indexes, foreign keys and CHECK constraints are
//! matched by their content first so they do not appear as false differences.
//!
//! Direction: `source` is the reference and `target` is the side to change so
//! it matches `source`. Unread or truncated tables/sections are marked clearly
//! and are never reported as missing.

use crate::util::copyfmt::{Dialect, is_numeric_type};
use db_core::ColumnInfo;
use db_core::structure::{StructCheck, StructColumn, StructForeignKey, StructIndex, bare_check};
use rust_i18n::t;
use std::collections::BTreeMap;

/// Which optional catalog facts a side was able to supply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchemaCaps {
    pub defaults: bool,
    pub auto_increment: bool,
    pub indexes: bool,
    pub foreign_keys: bool,
    pub checks: bool,
    pub comments: bool,
}

impl Default for SchemaCaps {
    fn default() -> Self {
        Self {
            defaults: true,
            auto_increment: true,
            indexes: true,
            foreign_keys: true,
            checks: true,
            comments: true,
        }
    }
}

/// Complete or partial structure read for one table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableDef {
    pub name: String,
    pub columns: Vec<StructColumn>,
    pub indexes: Vec<StructIndex>,
    pub foreign_keys: Vec<StructForeignKey>,
    pub checks: Vec<StructCheck>,
    /// True when `Catalog::structure` succeeded for this table.
    pub detail_loaded: bool,
    /// True when `foreign_keys` was populated (either from `structure()` or
    /// from schema-level `Catalog::foreign_keys()`).
    pub fks_loaded: bool,
    /// Set when `Catalog::structure` failed for this table.
    pub detail_error: Option<String>,
    /// Set when one or more detail lists hit the read cap.
    pub detail_truncated: bool,
}

impl TableDef {
    /// Builds a fallback table definition from bulk `Catalog::schema_columns`.
    pub fn from_columns(name: String, cols: Vec<ColumnInfo>) -> Self {
        Self {
            name,
            columns: cols
                .into_iter()
                .map(|c| StructColumn {
                    name: c.name,
                    type_name: c.type_name,
                    nullable: c.nullable,
                    default: None,
                    primary_key: c.primary_key,
                    auto_increment: false,
                    comment: None,
                    extra: None,
                })
                .collect(),
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            checks: Vec::new(),
            detail_loaded: false,
            fks_loaded: false,
            detail_error: None,
            detail_truncated: false,
        }
    }
}

/// Reads the server version string from an already-open driver via its catalog.
pub async fn read_server_version(d: &dyn db_core::Driver) -> Option<String> {
    let items = d.catalog()?.server_info(1).await.ok()?;
    items
        .iter()
        .find(|i| i.name.eq_ignore_ascii_case("version"))
        .or_else(|| items.first())
        .map(|i| i.value.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Read result of one schema side (source or target).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaSnapshot {
    pub schema: String,
    pub tables: Vec<TableDef>,
    pub caps: SchemaCaps,
    /// Engine dialect hint (used for MySQL 8 vs MariaDB default normalization).
    pub dialect: Option<Dialect>,
    /// True when the MySQL-family server is MariaDB (string defaults already quoted).
    pub is_mariadb: bool,
    /// False when a MySQL-family server version could not be read from the open driver.
    pub version_known: bool,
    /// True when the bulk table/column read was cut short.
    pub truncated: bool,
    /// Warning note when `Catalog::foreign_keys` failed at the schema level.
    pub fk_error: Option<String>,
    /// Optional note when a driver cannot supply detailed structure.
    pub note: Option<String>,
}

impl Default for SchemaSnapshot {
    fn default() -> Self {
        Self {
            schema: String::new(),
            tables: Vec::new(),
            caps: SchemaCaps::default(),
            dialect: None,
            is_mariadb: false,
            version_known: true,
            truncated: false,
            fk_error: None,
            note: None,
        }
    }
}

/// Status of a table or item relative to the target (changing target to match source).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffStatus {
    /// Present in source, missing in target (will be added/created).
    OnlySource,
    /// Missing in source, extra in target (will be dropped).
    OnlyTarget,
    /// Present in both, differs.
    Changed,
    /// Present in both, identical.
    Same,
}

/// Section of a table comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemSection {
    Column,
    Index,
    ForeignKey,
    Check,
}

/// Risk category for differences that are unchecked by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiskKind {
    DropTable,
    DropColumn,
    DropIndex,
    DropForeignKey,
    DropCheck,
    NarrowType,
    ChangeTypeFamily,
    NotNull,
    UniqueIndex,
    RequiredNoDefault,
}

impl RiskKind {
    pub fn warning_text(self) -> String {
        let key = match self {
            RiskKind::DropTable => "schema_compare.warn_drop_table",
            RiskKind::DropColumn => "schema_compare.warn_drop_col",
            RiskKind::DropIndex => "schema_compare.warn_drop_idx",
            RiskKind::DropForeignKey => "schema_compare.warn_drop_fk",
            RiskKind::DropCheck => "schema_compare.warn_drop_check",
            RiskKind::NarrowType => "schema_compare.warn_narrow_type",
            RiskKind::ChangeTypeFamily => "schema_compare.warn_change_type_family",
            RiskKind::NotNull => "schema_compare.warn_not_null",
            RiskKind::UniqueIndex => "schema_compare.warn_unique_idx",
            RiskKind::RequiredNoDefault => "schema_compare.warn_required_no_default",
        };
        t!(key).into_owned()
    }
}

/// Typed payload of one compared item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemData {
    Column {
        source: Option<StructColumn>,
        target: Option<StructColumn>,
        /// Individual column fields that differ (for highlighting).
        type_diff: bool,
        null_diff: bool,
        pk_diff: bool,
        default_diff: bool,
        auto_diff: bool,
        comment_diff: bool,
        on_update_diff: bool,
        generated_diff: bool,
    },
    Index {
        source: Option<StructIndex>,
        target: Option<StructIndex>,
        unique_diff: bool,
        cols_diff: bool,
        primary_diff: bool,
        kind_diff: bool,
    },
    ForeignKey {
        source: Option<StructForeignKey>,
        target: Option<StructForeignKey>,
        cols_diff: bool,
        ref_diff: bool,
        on_delete_diff: bool,
        on_update_diff: bool,
    },
    Check {
        source: Option<StructCheck>,
        target: Option<StructCheck>,
    },
}

/// One row on the right-hand detail grid of a table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffItem {
    /// Stable selection key within the schema compare (`table/section/id`).
    pub key: String,
    pub section: ItemSection,
    pub name: String,
    pub status: DiffStatus,
    pub data: ItemData,
    pub risk: Option<RiskKind>,
    /// True when the comparison may be inaccurate because a side was truncated/unread.
    pub uncertain: bool,
}

impl DiffItem {
    pub fn is_diff(&self) -> bool {
        self.status != DiffStatus::Same
    }

    pub fn default_selected(&self) -> bool {
        self.is_diff() && self.risk.is_none() && !self.uncertain
    }
}

/// One table in the schema comparison result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCompare {
    pub name: String,
    pub status: DiffStatus,
    /// Full source table definition (when present).
    pub source: Option<TableDef>,
    /// Full target table definition (when present).
    pub target: Option<TableDef>,
    pub items: Vec<DiffItem>,
    pub risk: Option<RiskKind>,
    /// True when table presence or contents could not be verified (truncation or read error).
    pub uncertain: bool,
    /// Warnings for unread/truncated sections on this table.
    pub warnings: Vec<String>,
    /// Sections that were skipped because one side could not supply them.
    pub skipped_sections: Vec<ItemSection>,
}

impl TableCompare {
    pub fn diff_count(&self) -> usize {
        self.items.iter().filter(|i| i.is_diff()).count()
    }

    pub fn default_selected(&self) -> bool {
        self.status != DiffStatus::Same && self.risk.is_none() && !self.uncertain
    }
}

/// Full comparison result between `source` and `target`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SchemaCompare {
    pub source_schema: String,
    pub target_schema: String,
    pub source_is_mariadb: bool,
    pub target_is_mariadb: bool,
    pub source_version_known: bool,
    pub target_version_known: bool,
    /// True when both sides loaded indexes (so PK changes are carried by PRIMARY index).
    pub indexes_compared: bool,
    pub tables: Vec<TableCompare>,
    pub warnings: Vec<String>,
    pub source_truncated: bool,
    pub target_truncated: bool,
}

impl SchemaCompare {
    pub fn diff_table_count(&self) -> usize {
        self.tables
            .iter()
            .filter(|t| t.status != DiffStatus::Same)
            .count()
    }

    pub fn same_table_count(&self) -> usize {
        self.tables
            .iter()
            .filter(|t| t.status == DiffStatus::Same)
            .count()
    }

    pub fn table(&self, name: &str) -> Option<&TableCompare> {
        self.tables.iter().find(|t| t.name == name)
    }

    /// Plain-text report for clipboard ("Copy report").
    pub fn report(&self, source_label: &str, target_label: &str) -> String {
        let mut lines = Vec::new();
        lines.push(t!("schema_compare.report_src", label = source_label).into_owned());
        lines.push(t!("schema_compare.report_tgt", label = target_label).into_owned());
        for w in &self.warnings {
            lines.push(format!("! {w}"));
        }
        lines.push(String::new());
        let missing: Vec<_> = self
            .tables
            .iter()
            .filter(|t| t.status == DiffStatus::OnlySource)
            .collect();
        let changed: Vec<_> = self
            .tables
            .iter()
            .filter(|t| t.status == DiffStatus::Changed)
            .collect();
        let extra: Vec<_> = self
            .tables
            .iter()
            .filter(|t| t.status == DiffStatus::OnlyTarget)
            .collect();
        let same = self.same_table_count();
        if missing.is_empty() && changed.is_empty() && extra.is_empty() {
            lines.push(t!("schema_compare.identical", n = same.to_string()).into_owned());
            return lines.join("\n");
        }
        if !missing.is_empty() {
            lines.push(
                t!(
                    "schema_compare.group_missing",
                    n = missing.len().to_string()
                )
                .into_owned(),
            );
            for tb in missing {
                lines.push(format!("  + {}", tb.name));
            }
        }
        if !changed.is_empty() {
            lines.push(t!("schema_compare.group_diff", n = changed.len().to_string()).into_owned());
            for tb in changed {
                lines.push(format!("  ~ {}", tb.name));
                for w in &tb.warnings {
                    lines.push(format!("    ! {w}"));
                }
                for it in tb.items.iter().filter(|i| i.is_diff()) {
                    let sym = status_symbol(it.status);
                    let desc = item_report_line(it);
                    lines.push(format!("    {sym} {desc}"));
                    if let Some(r) = it.risk {
                        lines.push(format!("      ! {}", r.warning_text()));
                    }
                }
            }
        }
        if !extra.is_empty() {
            lines.push(t!("schema_compare.group_extra", n = extra.len().to_string()).into_owned());
            for tb in extra {
                lines.push(format!("  - {}", tb.name));
            }
        }
        if same > 0 {
            lines.push(t!("schema_compare.same_note", n = same.to_string()).into_owned());
        }
        lines.join("\n")
    }
}

fn status_symbol(s: DiffStatus) -> &'static str {
    match s {
        DiffStatus::OnlySource => "+",
        DiffStatus::OnlyTarget => "-",
        DiffStatus::Changed => "~",
        DiffStatus::Same => "=",
    }
}

fn item_report_line(it: &DiffItem) -> String {
    match &it.data {
        ItemData::Column { source, target, .. } => {
            let s = source.as_ref().map(format_col).unwrap_or_default();
            let tg = target.as_ref().map(format_col).unwrap_or_default();
            match it.status {
                DiffStatus::OnlySource => format!("col {}: {s}", it.name),
                DiffStatus::OnlyTarget => format!("col {}: {tg}", it.name),
                _ => format!("col {}: {s}  |  {tg}", it.name),
            }
        }
        ItemData::Index { source, target, .. } => {
            let s = source.as_ref().map(format_index).unwrap_or_default();
            let tg = target.as_ref().map(format_index).unwrap_or_default();
            match it.status {
                DiffStatus::OnlySource => format!("idx {}: {s}", it.name),
                DiffStatus::OnlyTarget => format!("idx {}: {tg}", it.name),
                _ => format!("idx {}: {s}  |  {tg}", it.name),
            }
        }
        ItemData::ForeignKey { source, target, .. } => {
            let s = source.as_ref().map(format_fk).unwrap_or_default();
            let tg = target.as_ref().map(format_fk).unwrap_or_default();
            match it.status {
                DiffStatus::OnlySource => format!("fk {}: {s}", it.name),
                DiffStatus::OnlyTarget => format!("fk {}: {tg}", it.name),
                _ => format!("fk {}: {s}  |  {tg}", it.name),
            }
        }
        ItemData::Check { source, target } => {
            let s = source.as_ref().map(|c| c.expression.as_str()).unwrap_or("");
            let tg = target.as_ref().map(|c| c.expression.as_str()).unwrap_or("");
            match it.status {
                DiffStatus::OnlySource => format!("check {}: {s}", it.name),
                DiffStatus::OnlyTarget => format!("check {}: {tg}", it.name),
                _ => format!("check {}: {s}  |  {tg}", it.name),
            }
        }
    }
}

pub fn format_col(c: &StructColumn) -> String {
    let mut parts = vec![c.type_name.clone()];
    parts.push(if c.nullable { "NULL" } else { "NOT NULL" }.to_string());
    if c.primary_key {
        parts.push("PK".to_string());
    }
    if c.auto_increment {
        parts.push("AUTO".to_string());
    }
    if let Some(d) = c.default.as_deref().filter(|d| !d.trim().is_empty()) {
        parts.push(format!("DEFAULT {}", d.trim()));
    }
    parts.join(" ")
}

pub fn format_index(i: &StructIndex) -> String {
    let prefix = if i.primary {
        "PRIMARY "
    } else if i.unique {
        "UNIQUE "
    } else {
        ""
    };
    let kind = norm_idx_kind(&i.kind);
    let suffix = if kind != "btree" {
        format!(" [{}]", i.kind.trim())
    } else {
        String::new()
    };
    format!("{prefix}({}){suffix}", i.columns.join(", "))
}

pub fn format_fk(f: &StructForeignKey) -> String {
    let mut s = format!(
        "({}) → {}({})",
        f.columns.join(", "),
        f.ref_table,
        f.ref_columns.join(", ")
    );
    let del = norm_fk_rule(&f.on_delete);
    let upd = norm_fk_rule(&f.on_update);
    if del != "NO ACTION" {
        s.push_str(&format!(" ON DELETE {del}"));
    }
    if upd != "NO ACTION" {
        s.push_str(&format!(" ON UPDATE {upd}"));
    }
    s
}

/// Lower case with runs of whitespace normalized: `VARCHAR( 255 )` == `varchar(255)`.
pub fn norm_type(t: &str) -> String {
    let lower = t.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for w in lower.split_whitespace() {
        let glue = !out.is_empty()
            && !out.ends_with('(')
            && !out.ends_with(',')
            && !w.starts_with('(')
            && !w.starts_with(')')
            && !w.starts_with(',');
        if glue {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// Normalizes a default or CHECK expression: strips balanced outer parens,
/// collapses whitespace outside single-quoted string literals, and lowercases
/// outside quotes.
pub fn norm_expr(raw: &str) -> String {
    let stripped = bare_check(raw);
    let mut out = String::with_capacity(stripped.len());
    let mut in_quote = false;
    let mut chars = stripped.trim().chars().peekable();
    let mut pending_space = false;

    while let Some(c) = chars.next() {
        if in_quote {
            out.push(c);
            if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    in_quote = false;
                }
            }
            continue;
        }
        if c == '\'' {
            if pending_space && !out.is_empty() && !out.ends_with(['(', ',']) {
                out.push(' ');
            }
            pending_space = false;
            in_quote = true;
            out.push(c);
            continue;
        }
        if c.is_ascii_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if matches!(c, '(' | ')' | ',') {
            pending_space = false;
            out.push(c);
            continue;
        }
        if pending_space && !out.is_empty() && !out.ends_with(['(', ',']) {
            out.push(' ');
        }
        pending_space = false;
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Normalizes a column default value; treats empty string and nullable `NULL`
/// as absent (`None`).
pub fn norm_default(raw: Option<&str>, nullable: bool) -> Option<String> {
    let s = raw.map(str::trim).filter(|s| !s.is_empty())?;
    let n = norm_expr(s);
    if n.is_empty() || (nullable && n == "null") {
        None
    } else {
        Some(n)
    }
}

/// Normalizes a CHECK expression, also removing backticks/double-quotes around
/// simple identifiers so engine quoting style doesn't create false diffs.
fn norm_check_expr(raw: &str) -> String {
    let stripped = bare_check(raw);
    let mut out = String::with_capacity(stripped.len());
    let mut in_single = false;
    let mut chars = stripped.chars().peekable();
    while let Some(c) = chars.next() {
        if in_single {
            out.push(c);
            if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        match c {
            '\'' => {
                in_single = true;
                out.push(c);
            }
            '`' | '"' => {}
            _ => out.push(c),
        }
    }
    norm_expr(&out)
}

fn norm_fk_rule(rule: &str) -> String {
    let r = rule.trim().to_ascii_uppercase();
    if r.is_empty() {
        "NO ACTION".to_string()
    } else {
        r
    }
}

/// Heuristic: identifies names that database engines synthesize automatically.
pub fn is_auto_generated_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "primary"
        || lower.starts_with("sqlite_autoindex_")
        || lower.starts_with("sys_c")
        || lower.starts_with("sys_il")
        || lower.starts_with("pk__")
        || lower.starts_with("uq__")
        || lower.starts_with("fk__")
        || lower.starts_with("ck__")
        || lower.starts_with("df__")
        || lower.ends_with("_pkey")
        || lower.ends_with("_fkey")
        || lower.ends_with("_key")
        || lower.ends_with("_check")
        || (lower.starts_with("check_")
            && lower["check_".len()..].chars().all(|c| c.is_ascii_digit()))
        || lower.contains("_fk")
            && lower
                .rsplit_once("_fk")
                .is_some_and(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

#[derive(PartialEq, Eq)]
enum Dim {
    Nums(Vec<i64>),
    Max,
}

fn parse_type_dim(ty: &str) -> (String, Option<Dim>) {
    let norm = norm_type(ty);
    let base_raw = norm
        .split_once('(')
        .map_or(norm.as_str(), |(b, _)| b.trim());
    let base = match base_raw {
        "character varying" | "char varying" => "varchar",
        "integer" | "int4" => "int",
        "int2" => "smallint",
        "int8" => "bigint",
        "numeric" | "dec" => "decimal",
        "float8" | "double precision" => "double",
        "float4" | "real" => "float",
        other => other,
    }
    .to_string();
    let Some(open) = norm.find('(') else {
        return (base, None);
    };
    let Some(close) = norm.rfind(')') else {
        return (base, None);
    };
    let inner = norm[open + 1..close].trim();
    if inner == "max" {
        return (base, Some(Dim::Max));
    }
    let inner = inner
        .strip_suffix("char")
        .or_else(|| inner.strip_suffix("byte"))
        .map_or(inner, str::trim);
    let mut nums = Vec::new();
    for part in inner.split(',') {
        let Ok(n) = part.trim().parse::<i64>() else {
            return (base, None);
        };
        nums.push(n);
    }
    if nums.is_empty() || nums.len() > 2 {
        return (base, None);
    }
    (base, Some(Dim::Nums(nums)))
}

fn int_rank(base: &str) -> Option<u8> {
    match base {
        "tinyint" => Some(1),
        "smallint" => Some(2),
        "mediumint" => Some(3),
        "int" => Some(4),
        "bigint" => Some(5),
        _ => None,
    }
}

fn float_rank(base: &str) -> Option<u8> {
    match base {
        "float" => Some(1),
        "double" => Some(2),
        _ => None,
    }
}

fn text_rank(base: &str) -> Option<u8> {
    match base {
        "tinytext" => Some(1),
        "text" => Some(2),
        "mediumtext" => Some(3),
        "longtext" => Some(4),
        _ => None,
    }
}

fn blob_rank(base: &str) -> Option<u8> {
    match base {
        "tinyblob" => Some(1),
        "blob" => Some(2),
        "mediumblob" => Some(3),
        "longblob" => Some(4),
        _ => None,
    }
}

/// Risk of changing target column type `from` to source column type `to`:
/// `NarrowType` when the same family shrinks, `ChangeTypeFamily` when crossing
/// type families (e.g. `INTEGER` -> `REAL`, `VARCHAR` -> `INT`).
pub fn type_change_risk(from: &str, to: &str) -> Option<RiskKind> {
    if norm_type(from) == norm_type(to) {
        return None;
    }
    let (b1, d1) = parse_type_dim(from);
    let (b2, d2) = parse_type_dim(to);
    if b1 == b2 {
        let narrowed = match (d1, d2) {
            (_, Some(Dim::Max)) => false,
            (Some(Dim::Max), Some(Dim::Nums(_))) => true,
            (Some(Dim::Nums(a)), Some(Dim::Nums(b))) => match (a.as_slice(), b.as_slice()) {
                ([n1], [n2]) => n2 < n1,
                ([p1, s1], [p2, s2]) => {
                    // Use signed arithmetic so Oracle NUMBER(5,10) and negative scales never underflow.
                    p2 < p1 || s2 < s1 || p2.saturating_sub(*s2) < p1.saturating_sub(*s1)
                }
                _ => true,
            },
            (None, Some(_)) | (Some(_), None) => true,
            (None, None) => false,
        };
        return narrowed.then_some(RiskKind::NarrowType);
    }
    if let (Some(r1), Some(r2)) = (int_rank(&b1), int_rank(&b2)) {
        return (r2 < r1).then_some(RiskKind::NarrowType);
    }
    if let (Some(r1), Some(r2)) = (float_rank(&b1), float_rank(&b2)) {
        return (r2 < r1).then_some(RiskKind::NarrowType);
    }
    if let (Some(r1), Some(r2)) = (text_rank(&b1), text_rank(&b2)) {
        return (r2 < r1).then_some(RiskKind::NarrowType);
    }
    if let (Some(r1), Some(r2)) = (blob_rank(&b1), blob_rank(&b2)) {
        return (r2 < r1).then_some(RiskKind::NarrowType);
    }
    // varchar/char/nvarchar -> unbounded text is widening; reverse is narrowing.
    if matches!(b1.as_str(), "varchar" | "char" | "nvarchar" | "nchar") && text_rank(&b2).is_some()
    {
        return None;
    }
    if matches!(b2.as_str(), "varchar" | "char" | "nvarchar" | "nchar") && text_rank(&b1).is_some()
    {
        return Some(RiskKind::NarrowType);
    }
    Some(RiskKind::ChangeTypeFamily)
}

/// True when changing target column type `from` to source column type `to`
/// may truncate data or fail conversion.
pub fn is_narrowing_type(from: &str, to: &str) -> bool {
    type_change_risk(from, to).is_some()
}

/// True when a default draws from a sequence: PostgreSQL `nextval('s')`, Oracle identity `"S"."ISEQ$_1".nextval`.
pub fn is_sequence_default(def: Option<&str>) -> bool {
    def.is_some_and(|d| d.to_ascii_lowercase().contains("nextval"))
}

/// Index kind without the constraint marker; the plain kinds all read `btree`.
pub(crate) fn norm_idx_kind(kind: &str) -> String {
    let k = kind.trim().to_ascii_lowercase().replace("(constraint)", "");
    let k = k.split_whitespace().collect::<Vec<_>>().join(" ");
    match k.as_str() {
        "" | "btree" | "normal" => "btree".to_string(),
        other => other.to_string(),
    }
}

fn norm_on_update(extra: Option<&str>) -> Option<String> {
    let e = extra?.trim();
    let lower = e.to_ascii_lowercase();
    let idx = lower.find("on update ")?;
    let rest = e[idx + "on update ".len()..].trim_start();
    if rest.is_empty() {
        return None;
    }
    let mut end = 0usize;
    let mut depth = 0usize;
    for (i, ch) in rest.char_indices() {
        match ch {
            '(' => {
                depth += 1;
                end = i + 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
                end = i + 1;
                if depth == 0 {
                    break;
                }
            }
            c if depth == 0 && c.is_ascii_whitespace() => break,
            c => end = i + c.len_utf8(),
        }
    }
    let expr = rest[..end].trim();
    (!expr.is_empty()).then(|| norm_expr(expr))
}

fn norm_is_generated(extra: Option<&str>) -> bool {
    let Some(e) = extra else {
        return false;
    };
    let lower = e.to_ascii_lowercase();
    let stripped = lower.replace("default_generated", "");
    stripped.contains("generated") || e.trim_start().to_ascii_uppercase().starts_with("AS ")
}

fn norm_col_default_for_side(
    c: &StructColumn,
    dialect: Option<Dialect>,
    is_mariadb: bool,
) -> Option<String> {
    let raw = c
        .default
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    if dialect == Some(Dialect::Mysql) && !is_mariadb {
        let lower = raw.to_ascii_lowercase();
        let is_quoted = raw.starts_with('\'') && raw.ends_with('\'') && raw.len() >= 2;
        let is_temporal = lower.starts_with("current_timestamp")
            || lower.starts_with("localtime")
            || lower.starts_with("localtimestamp")
            || lower == "current_date"
            || lower == "current_time";
        let is_default_gen = c.extra.as_deref().is_some_and(|e| {
            e.split_whitespace()
                .any(|tok| tok.eq_ignore_ascii_case("DEFAULT_GENERATED"))
        });
        let is_num = is_numeric_type(&c.type_name)
            && raw
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-' | b'e' | b'E'));
        if lower != "null" && !is_quoted && !is_temporal && !is_default_gen && !is_num {
            let quoted = format!("'{}'", raw.replace('\'', "''"));
            return norm_default(Some(&quoted), c.nullable);
        }
    }
    norm_default(Some(raw), c.nullable)
}

fn by_name<T>(items: impl IntoIterator<Item = (String, T)>) -> BTreeMap<String, (String, T)> {
    items
        .into_iter()
        .map(|(n, v)| (n.to_lowercase(), (n, v)))
        .collect()
}

fn cols_key(cols: &[String]) -> Vec<String> {
    cols.iter().map(|c| c.to_lowercase()).collect()
}

fn fk_ref_key(fk: &StructForeignKey, side_schema: &str) -> String {
    let ref_t = fk.ref_table.to_lowercase();
    if fk.ref_schema.is_empty() || fk.ref_schema.eq_ignore_ascii_case(side_schema) {
        ref_t
    } else {
        format!("{}.{ref_t}", fk.ref_schema.to_lowercase())
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "comparison flags are explicit per capability"
)]
fn compare_columns(
    table: &str,
    src_cols: &[StructColumn],
    tgt_cols: &[StructColumn],
    src_dialect: Option<Dialect>,
    tgt_dialect: Option<Dialect>,
    src_is_mariadb: bool,
    tgt_is_mariadb: bool,
    cmp_defaults: bool,
    cmp_auto: bool,
    cmp_comments: bool,
) -> Vec<DiffItem> {
    let src_map = by_name(src_cols.iter().map(|c| (c.name.clone(), c)));
    let tgt_map = by_name(tgt_cols.iter().map(|c| (c.name.clone(), c)));
    let mut items = Vec::new();
    for s in src_cols {
        let key = format!("{table}/col/{}", s.name.to_lowercase());
        match tgt_map.get(&s.name.to_lowercase()) {
            None => {
                let has_default = s.default.as_deref().is_some_and(|d| !d.trim().is_empty());
                let risk = (!s.nullable && !has_default && !s.auto_increment)
                    .then_some(RiskKind::RequiredNoDefault);
                items.push(DiffItem {
                    key,
                    section: ItemSection::Column,
                    name: s.name.clone(),
                    status: DiffStatus::OnlySource,
                    data: ItemData::Column {
                        source: Some(s.clone()),
                        target: None,
                        type_diff: false,
                        null_diff: false,
                        pk_diff: false,
                        default_diff: false,
                        auto_diff: false,
                        comment_diff: false,
                        on_update_diff: false,
                        generated_diff: false,
                    },
                    risk,
                    uncertain: false,
                });
            }
            Some((_, tg)) => {
                let type_diff = norm_type(&s.type_name) != norm_type(&tg.type_name);
                let null_diff = s.nullable != tg.nullable;
                let pk_diff = s.primary_key != tg.primary_key;
                let auto_diff = cmp_auto && s.auto_increment != tg.auto_increment;
                // Sequence names differ on every server; both sides numbering themselves is enough.
                let both_sequences = s.auto_increment
                    && tg.auto_increment
                    && (is_sequence_default(s.default.as_deref())
                        || is_sequence_default(tg.default.as_deref()));
                let default_diff = cmp_defaults
                    && !both_sequences
                    && norm_col_default_for_side(s, src_dialect, src_is_mariadb)
                        != norm_col_default_for_side(tg, tgt_dialect, tgt_is_mariadb);
                let comment_diff = cmp_comments
                    && s.comment
                        .as_deref()
                        .map(str::trim)
                        .filter(|x| !x.is_empty())
                        != tg
                            .comment
                            .as_deref()
                            .map(str::trim)
                            .filter(|x| !x.is_empty());
                let on_update_diff = cmp_defaults
                    && norm_on_update(s.extra.as_deref()) != norm_on_update(tg.extra.as_deref());
                let generated_diff = cmp_defaults
                    && norm_is_generated(s.extra.as_deref())
                        != norm_is_generated(tg.extra.as_deref());
                let differs = type_diff
                    || null_diff
                    || pk_diff
                    || default_diff
                    || auto_diff
                    || comment_diff
                    || on_update_diff
                    || generated_diff;
                let risk = if null_diff && tg.nullable && !s.nullable {
                    Some(RiskKind::NotNull)
                } else if type_diff {
                    type_change_risk(&tg.type_name, &s.type_name)
                } else {
                    None
                };
                items.push(DiffItem {
                    key,
                    section: ItemSection::Column,
                    name: s.name.clone(),
                    status: if differs {
                        DiffStatus::Changed
                    } else {
                        DiffStatus::Same
                    },
                    data: ItemData::Column {
                        source: Some(s.clone()),
                        target: Some((*tg).clone()),
                        type_diff,
                        null_diff,
                        pk_diff,
                        default_diff,
                        auto_diff,
                        comment_diff,
                        on_update_diff,
                        generated_diff,
                    },
                    risk,
                    uncertain: false,
                });
            }
        }
    }
    for tg in tgt_cols {
        if !src_map.contains_key(&tg.name.to_lowercase()) {
            let key = format!("{table}/col/{}", tg.name.to_lowercase());
            items.push(DiffItem {
                key,
                section: ItemSection::Column,
                name: tg.name.clone(),
                status: DiffStatus::OnlyTarget,
                data: ItemData::Column {
                    source: None,
                    target: Some(tg.clone()),
                    type_diff: false,
                    null_diff: false,
                    pk_diff: false,
                    default_diff: false,
                    auto_diff: false,
                    comment_diff: false,
                    on_update_diff: false,
                    generated_diff: false,
                },
                risk: Some(RiskKind::DropColumn),
                uncertain: false,
            });
        }
    }
    items
}

fn pair_indexes(table: &str, src_idx: &[StructIndex], tgt_idx: &[StructIndex]) -> Vec<DiffItem> {
    let mut s_used = vec![false; src_idx.len()];
    let mut t_used = vec![false; tgt_idx.len()];
    let mut pairs: Vec<(Option<usize>, Option<usize>)> = Vec::new();

    // 1. Primary key index pairs with primary key index regardless of name.
    if let (Some(si), Some(ti)) = (
        src_idx.iter().position(|i| i.primary),
        tgt_idx.iter().position(|i| i.primary),
    ) {
        s_used[si] = true;
        t_used[ti] = true;
        pairs.push((Some(si), Some(ti)));
    }

    // 2. Non-primary exact non-auto name match.
    for (si, s) in src_idx.iter().enumerate() {
        if s_used[si] || s.primary || is_auto_generated_name(&s.name) {
            continue;
        }
        if let Some(ti) = tgt_idx.iter().enumerate().position(|(ti, t)| {
            !t_used[ti]
                && !t.primary
                && !is_auto_generated_name(&t.name)
                && t.name.eq_ignore_ascii_case(&s.name)
        }) {
            s_used[si] = true;
            t_used[ti] = true;
            pairs.push((Some(si), Some(ti)));
        }
    }

    // 3. Remaining non-primary: identical content `(unique, columns, kind)`.
    for (si, s) in src_idx.iter().enumerate() {
        if s_used[si] || s.primary {
            continue;
        }
        let sc = cols_key(&s.columns);
        let sk = norm_idx_kind(&s.kind);
        if let Some(ti) = tgt_idx.iter().enumerate().position(|(ti, t)| {
            !t_used[ti]
                && !t.primary
                && t.unique == s.unique
                && cols_key(&t.columns) == sc
                && norm_idx_kind(&t.kind) == sk
        }) {
            s_used[si] = true;
            t_used[ti] = true;
            pairs.push((Some(si), Some(ti)));
        }
    }

    // 4. Remaining non-primary: same column list (e.g. unique vs non-unique).
    for (si, s) in src_idx.iter().enumerate() {
        if s_used[si] || s.primary {
            continue;
        }
        let sc = cols_key(&s.columns);
        if let Some(ti) = tgt_idx
            .iter()
            .enumerate()
            .position(|(ti, t)| !t_used[ti] && !t.primary && cols_key(&t.columns) == sc)
        {
            s_used[si] = true;
            t_used[ti] = true;
            pairs.push((Some(si), Some(ti)));
        }
    }

    for (si, used) in s_used.iter().enumerate() {
        if !used {
            pairs.push((Some(si), None));
        }
    }
    for (ti, used) in t_used.iter().enumerate() {
        if !used {
            pairs.push((None, Some(ti)));
        }
    }

    let mut items: Vec<DiffItem> = pairs
        .into_iter()
        .map(|(si, ti)| {
            let s = si.map(|i| &src_idx[i]);
            let tg = ti.map(|i| &tgt_idx[i]);
            let name = s
                .map(|i| i.name.clone())
                .or_else(|| tg.map(|i| i.name.clone()))
                .unwrap_or_default();
            let key = format!("{table}/idx/{}", name.to_lowercase());
            match (s, tg) {
                (Some(s), None) => DiffItem {
                    key,
                    section: ItemSection::Index,
                    name,
                    status: DiffStatus::OnlySource,
                    data: ItemData::Index {
                        source: Some(s.clone()),
                        target: None,
                        unique_diff: false,
                        cols_diff: false,
                        primary_diff: false,
                        kind_diff: false,
                    },
                    risk: (s.unique && !s.primary).then_some(RiskKind::UniqueIndex),
                    uncertain: false,
                },
                (None, Some(tg)) => DiffItem {
                    key,
                    section: ItemSection::Index,
                    name,
                    status: DiffStatus::OnlyTarget,
                    data: ItemData::Index {
                        source: None,
                        target: Some(tg.clone()),
                        unique_diff: false,
                        cols_diff: false,
                        primary_diff: false,
                        kind_diff: false,
                    },
                    risk: Some(RiskKind::DropIndex),
                    uncertain: false,
                },
                (Some(s), Some(tg)) => {
                    let unique_diff = s.unique != tg.unique;
                    let cols_diff = cols_key(&s.columns) != cols_key(&tg.columns);
                    let primary_diff = s.primary != tg.primary;
                    let kind_diff = norm_idx_kind(&s.kind) != norm_idx_kind(&tg.kind);
                    let differs = unique_diff || cols_diff || primary_diff || kind_diff;
                    let risk = (unique_diff && s.unique && !tg.unique && !s.primary)
                        .then_some(RiskKind::UniqueIndex);
                    DiffItem {
                        key,
                        section: ItemSection::Index,
                        name,
                        status: if differs {
                            DiffStatus::Changed
                        } else {
                            DiffStatus::Same
                        },
                        data: ItemData::Index {
                            source: Some(s.clone()),
                            target: Some(tg.clone()),
                            unique_diff,
                            cols_diff,
                            primary_diff,
                            kind_diff,
                        },
                        risk,
                        uncertain: false,
                    }
                }
                (None, None) => unreachable!(),
            }
        })
        .collect();
    // Deduplicate keys when two auto-named items collapse to the same lowercase label.
    dedup_keys(&mut items);
    items
}

fn pair_fks(
    table: &str,
    src_schema: &str,
    tgt_schema: &str,
    src_fks: &[StructForeignKey],
    tgt_fks: &[StructForeignKey],
) -> Vec<DiffItem> {
    let mut s_used = vec![false; src_fks.len()];
    let mut t_used = vec![false; tgt_fks.len()];
    let mut pairs: Vec<(Option<usize>, Option<usize>)> = Vec::new();

    // 1. Exact content match (ignoring constraint name).
    for (si, s) in src_fks.iter().enumerate() {
        let sc = cols_key(&s.columns);
        let sr = fk_ref_key(s, src_schema);
        let src_rc = cols_key(&s.ref_columns);
        let sd = norm_fk_rule(&s.on_delete);
        let su = norm_fk_rule(&s.on_update);
        if let Some(ti) = tgt_fks.iter().enumerate().position(|(ti, t)| {
            !t_used[ti]
                && cols_key(&t.columns) == sc
                && fk_ref_key(t, tgt_schema) == sr
                && cols_key(&t.ref_columns) == src_rc
                && norm_fk_rule(&t.on_delete) == sd
                && norm_fk_rule(&t.on_update) == su
        }) {
            s_used[si] = true;
            t_used[ti] = true;
            pairs.push((Some(si), Some(ti)));
        }
    }

    // 2. Same columns + target (different ON DELETE / ON UPDATE rule).
    for (si, s) in src_fks.iter().enumerate() {
        if s_used[si] {
            continue;
        }
        let sc = cols_key(&s.columns);
        let sr = fk_ref_key(s, src_schema);
        let src_rc = cols_key(&s.ref_columns);
        if let Some(ti) = tgt_fks.iter().enumerate().position(|(ti, t)| {
            !t_used[ti]
                && cols_key(&t.columns) == sc
                && fk_ref_key(t, tgt_schema) == sr
                && cols_key(&t.ref_columns) == src_rc
        }) {
            s_used[si] = true;
            t_used[ti] = true;
            pairs.push((Some(si), Some(ti)));
        }
    }

    for (si, used) in s_used.iter().enumerate() {
        if !used {
            pairs.push((Some(si), None));
        }
    }
    for (ti, used) in t_used.iter().enumerate() {
        if !used {
            pairs.push((None, Some(ti)));
        }
    }

    let mut items: Vec<DiffItem> = pairs
        .into_iter()
        .map(|(si, ti)| {
            let s = si.map(|i| &src_fks[i]);
            let tg = ti.map(|i| &tgt_fks[i]);
            let name = s
                .map(|f| f.name.clone())
                .or_else(|| tg.map(|f| f.name.clone()))
                .unwrap_or_default();
            let key = format!("{table}/fk/{}", name.to_lowercase());
            match (s, tg) {
                (Some(s), None) => DiffItem {
                    key,
                    section: ItemSection::ForeignKey,
                    name,
                    status: DiffStatus::OnlySource,
                    data: ItemData::ForeignKey {
                        source: Some(s.clone()),
                        target: None,
                        cols_diff: false,
                        ref_diff: false,
                        on_delete_diff: false,
                        on_update_diff: false,
                    },
                    risk: None,
                    uncertain: false,
                },
                (None, Some(tg)) => DiffItem {
                    key,
                    section: ItemSection::ForeignKey,
                    name,
                    status: DiffStatus::OnlyTarget,
                    data: ItemData::ForeignKey {
                        source: None,
                        target: Some(tg.clone()),
                        cols_diff: false,
                        ref_diff: false,
                        on_delete_diff: false,
                        on_update_diff: false,
                    },
                    risk: Some(RiskKind::DropForeignKey),
                    uncertain: false,
                },
                (Some(s), Some(tg)) => {
                    let cols_diff = cols_key(&s.columns) != cols_key(&tg.columns);
                    let ref_diff = fk_ref_key(s, src_schema) != fk_ref_key(tg, tgt_schema)
                        || cols_key(&s.ref_columns) != cols_key(&tg.ref_columns);
                    let on_delete_diff = norm_fk_rule(&s.on_delete) != norm_fk_rule(&tg.on_delete);
                    let on_update_diff = norm_fk_rule(&s.on_update) != norm_fk_rule(&tg.on_update);
                    let differs = cols_diff || ref_diff || on_delete_diff || on_update_diff;
                    DiffItem {
                        key,
                        section: ItemSection::ForeignKey,
                        name,
                        status: if differs {
                            DiffStatus::Changed
                        } else {
                            DiffStatus::Same
                        },
                        data: ItemData::ForeignKey {
                            source: Some(s.clone()),
                            target: Some(tg.clone()),
                            cols_diff,
                            ref_diff,
                            on_delete_diff,
                            on_update_diff,
                        },
                        risk: None,
                        uncertain: false,
                    }
                }
                (None, None) => unreachable!(),
            }
        })
        .collect();
    dedup_keys(&mut items);
    items
}

fn pair_checks(
    table: &str,
    src_checks: &[StructCheck],
    tgt_checks: &[StructCheck],
) -> Vec<DiffItem> {
    let mut s_used = vec![false; src_checks.len()];
    let mut t_used = vec![false; tgt_checks.len()];
    let mut pairs: Vec<(Option<usize>, Option<usize>)> = Vec::new();

    // 1. Exact normalized expression match (ignores auto-generated names).
    for (si, s) in src_checks.iter().enumerate() {
        let se = norm_check_expr(&s.expression);
        if let Some(ti) = tgt_checks
            .iter()
            .enumerate()
            .position(|(ti, t)| !t_used[ti] && norm_check_expr(&t.expression) == se)
        {
            s_used[si] = true;
            t_used[ti] = true;
            pairs.push((Some(si), Some(ti)));
        }
    }

    // 2. Remaining checks: explicit non-auto name match.
    for (si, s) in src_checks.iter().enumerate() {
        if s_used[si] || is_auto_generated_name(&s.name) {
            continue;
        }
        if let Some(ti) = tgt_checks.iter().enumerate().position(|(ti, t)| {
            !t_used[ti] && !is_auto_generated_name(&t.name) && t.name.eq_ignore_ascii_case(&s.name)
        }) {
            s_used[si] = true;
            t_used[ti] = true;
            pairs.push((Some(si), Some(ti)));
        }
    }

    for (si, used) in s_used.iter().enumerate() {
        if !used {
            pairs.push((Some(si), None));
        }
    }
    for (ti, used) in t_used.iter().enumerate() {
        if !used {
            pairs.push((None, Some(ti)));
        }
    }

    let mut items: Vec<DiffItem> = pairs
        .into_iter()
        .map(|(si, ti)| {
            let s = si.map(|i| &src_checks[i]);
            let tg = ti.map(|i| &tgt_checks[i]);
            let name = s
                .map(|c| c.name.clone())
                .or_else(|| tg.map(|c| c.name.clone()))
                .unwrap_or_default();
            let key = format!("{table}/chk/{}", name.to_lowercase());
            match (s, tg) {
                (Some(s), None) => DiffItem {
                    key,
                    section: ItemSection::Check,
                    name,
                    status: DiffStatus::OnlySource,
                    data: ItemData::Check {
                        source: Some(s.clone()),
                        target: None,
                    },
                    risk: None,
                    uncertain: false,
                },
                (None, Some(tg)) => DiffItem {
                    key,
                    section: ItemSection::Check,
                    name,
                    status: DiffStatus::OnlyTarget,
                    data: ItemData::Check {
                        source: None,
                        target: Some(tg.clone()),
                    },
                    risk: Some(RiskKind::DropCheck),
                    uncertain: false,
                },
                (Some(s), Some(tg)) => {
                    let same = norm_check_expr(&s.expression) == norm_check_expr(&tg.expression);
                    DiffItem {
                        key,
                        section: ItemSection::Check,
                        name,
                        status: if same {
                            DiffStatus::Same
                        } else {
                            DiffStatus::Changed
                        },
                        data: ItemData::Check {
                            source: Some(s.clone()),
                            target: Some(tg.clone()),
                        },
                        risk: None,
                        uncertain: false,
                    }
                }
                (None, None) => unreachable!(),
            }
        })
        .collect();
    dedup_keys(&mut items);
    items
}

fn dedup_keys(items: &mut [DiffItem]) {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for it in items.iter_mut() {
        let base = it.key.clone();
        let n = counts.entry(base.clone()).or_insert(0);
        if *n > 0 {
            it.key = format!("{base}#{n}");
        }
        *n += 1;
    }
}

#[expect(clippy::too_many_arguments, reason = "explicit per-side metadata")]
fn compare_table_pair(
    source_schema: &str,
    target_schema: &str,
    src_dialect: Option<Dialect>,
    tgt_dialect: Option<Dialect>,
    src_is_mariadb: bool,
    tgt_is_mariadb: bool,
    src_caps: SchemaCaps,
    tgt_caps: SchemaCaps,
    src: &TableDef,
    tgt: &TableDef,
) -> (TableCompare, bool) {
    let mut warnings = Vec::new();
    let mut skipped_sections = Vec::new();
    if let Some(err) = &src.detail_error {
        warnings.push(t!("schema_compare.table_unread_src", msg = err).into_owned());
    }
    if let Some(err) = &tgt.detail_error {
        warnings.push(t!("schema_compare.table_unread_tgt", msg = err).into_owned());
    }
    if src.detail_truncated || tgt.detail_truncated {
        warnings.push(t!("schema_compare.table_truncated").into_owned());
    }

    let both_detail = src.detail_loaded && tgt.detail_loaded;
    let cmp_defaults = both_detail && src_caps.defaults && tgt_caps.defaults;
    let cmp_auto = both_detail && src_caps.auto_increment && tgt_caps.auto_increment;
    let cmp_comments = both_detail && src_caps.comments && tgt_caps.comments;
    let cmp_indexes = both_detail
        && src_caps.indexes
        && tgt_caps.indexes
        && !src.detail_truncated
        && !tgt.detail_truncated;
    let cmp_fks = src_caps.foreign_keys
        && tgt_caps.foreign_keys
        && src.fks_loaded
        && tgt.fks_loaded
        && !src.detail_truncated
        && !tgt.detail_truncated;
    let cmp_checks = both_detail
        && src_caps.checks
        && tgt_caps.checks
        && !src.detail_truncated
        && !tgt.detail_truncated;

    if !cmp_indexes {
        skipped_sections.push(ItemSection::Index);
    }
    if !cmp_fks {
        skipped_sections.push(ItemSection::ForeignKey);
    }
    if !cmp_checks {
        skipped_sections.push(ItemSection::Check);
    }

    let mut items = compare_columns(
        &src.name,
        &src.columns,
        &tgt.columns,
        src_dialect,
        tgt_dialect,
        src_is_mariadb,
        tgt_is_mariadb,
        cmp_defaults,
        cmp_auto,
        cmp_comments,
    );
    if cmp_indexes {
        items.extend(pair_indexes(&src.name, &src.indexes, &tgt.indexes));
    }
    if cmp_fks {
        items.extend(pair_fks(
            &src.name,
            source_schema,
            target_schema,
            &src.foreign_keys,
            &tgt.foreign_keys,
        ));
    }
    if cmp_checks {
        items.extend(pair_checks(&src.name, &src.checks, &tgt.checks));
    }

    let has_diff = items.iter().any(DiffItem::is_diff);
    let uncertain = !both_detail
        || src.detail_error.is_some()
        || tgt.detail_error.is_some()
        || src.detail_truncated
        || tgt.detail_truncated;
    if uncertain && has_diff {
        for it in &mut items {
            if it.is_diff() {
                it.uncertain = true;
            }
        }
    }

    (
        TableCompare {
            name: src.name.clone(),
            status: if has_diff {
                DiffStatus::Changed
            } else {
                DiffStatus::Same
            },
            source: Some(src.clone()),
            target: Some(tgt.clone()),
            items,
            risk: None,
            uncertain,
            warnings,
            skipped_sections,
        },
        cmp_indexes,
    )
}

fn single_side_items(table: &TableDef, status: DiffStatus, uncertain: bool) -> Vec<DiffItem> {
    let mut items = Vec::new();
    for c in &table.columns {
        items.push(DiffItem {
            key: format!("{}/col/{}", table.name, c.name.to_lowercase()),
            section: ItemSection::Column,
            name: c.name.clone(),
            status,
            data: ItemData::Column {
                source: (status == DiffStatus::OnlySource).then(|| c.clone()),
                target: (status == DiffStatus::OnlyTarget).then(|| c.clone()),
                type_diff: false,
                null_diff: false,
                pk_diff: false,
                default_diff: false,
                auto_diff: false,
                comment_diff: false,
                on_update_diff: false,
                generated_diff: false,
            },
            risk: None,
            uncertain,
        });
    }
    for i in &table.indexes {
        items.push(DiffItem {
            key: format!("{}/idx/{}", table.name, i.name.to_lowercase()),
            section: ItemSection::Index,
            name: i.name.clone(),
            status,
            data: ItemData::Index {
                source: (status == DiffStatus::OnlySource).then(|| i.clone()),
                target: (status == DiffStatus::OnlyTarget).then(|| i.clone()),
                unique_diff: false,
                cols_diff: false,
                primary_diff: false,
                kind_diff: false,
            },
            risk: None,
            uncertain,
        });
    }
    for f in &table.foreign_keys {
        items.push(DiffItem {
            key: format!("{}/fk/{}", table.name, f.name.to_lowercase()),
            section: ItemSection::ForeignKey,
            name: f.name.clone(),
            status,
            data: ItemData::ForeignKey {
                source: (status == DiffStatus::OnlySource).then(|| f.clone()),
                target: (status == DiffStatus::OnlyTarget).then(|| f.clone()),
                cols_diff: false,
                ref_diff: false,
                on_delete_diff: false,
                on_update_diff: false,
            },
            risk: None,
            uncertain,
        });
    }
    for ch in &table.checks {
        items.push(DiffItem {
            key: format!("{}/chk/{}", table.name, ch.name.to_lowercase()),
            section: ItemSection::Check,
            name: ch.name.clone(),
            status,
            data: ItemData::Check {
                source: (status == DiffStatus::OnlySource).then(|| ch.clone()),
                target: (status == DiffStatus::OnlyTarget).then(|| ch.clone()),
            },
            risk: None,
            uncertain,
        });
    }
    dedup_keys(&mut items);
    items
}

/// Compares `source` and `target` snapshots. The meaning is always: change
/// `target` so it matches `source`.
pub fn compare_schemas(source: &SchemaSnapshot, target: &SchemaSnapshot) -> SchemaCompare {
    let mut warnings = Vec::new();
    if source.truncated {
        warnings.push(t!("schema_compare.truncated_src").into_owned());
    }
    if target.truncated {
        warnings.push(t!("schema_compare.truncated_tgt").into_owned());
    }
    if let Some(n) = &source.note {
        warnings.push(n.clone());
    }
    if let Some(n) = &target.note {
        warnings.push(n.clone());
    }
    if let Some(e) = &source.fk_error {
        warnings.push(t!("schema_compare.fk_unread_src", msg = e).into_owned());
    }
    if let Some(e) = &target.fk_error {
        warnings.push(t!("schema_compare.fk_unread_tgt", msg = e).into_owned());
    }

    let sa = by_name(source.tables.iter().map(|t| (t.name.clone(), t)));
    let tb = by_name(target.tables.iter().map(|t| (t.name.clone(), t)));
    let mut keys: Vec<String> = sa.keys().chain(tb.keys()).cloned().collect();
    keys.sort();
    keys.dedup();

    let mut tables = Vec::with_capacity(keys.len());
    let mut any_indexes_compared = false;
    for key in keys {
        match (sa.get(&key), tb.get(&key)) {
            (Some((_, s)), None) => {
                // If target was truncated or source details were not loaded, cannot create safely.
                let uncertain = target.truncated || !s.detail_loaded || s.detail_error.is_some();
                let mut tw = Vec::new();
                if target.truncated {
                    tw.push(t!("schema_compare.truncated_tgt").into_owned());
                }
                if !s.detail_loaded && s.detail_error.is_none() {
                    tw.push(t!("schema_compare.unsup_incomplete_detail").into_owned());
                }
                if let Some(err) = &s.detail_error {
                    tw.push(t!("schema_compare.table_unread_src", msg = err).into_owned());
                }
                tables.push(TableCompare {
                    name: s.name.clone(),
                    status: DiffStatus::OnlySource,
                    source: Some((*s).clone()),
                    target: None,
                    items: single_side_items(s, DiffStatus::OnlySource, uncertain),
                    risk: None,
                    uncertain,
                    warnings: tw,
                    skipped_sections: Vec::new(),
                });
            }
            (None, Some((_, tg))) => {
                // If source was truncated or target details were not loaded, cannot drop safely.
                let uncertain = source.truncated || !tg.detail_loaded || tg.detail_error.is_some();
                let mut tw = Vec::new();
                if source.truncated {
                    tw.push(t!("schema_compare.truncated_src").into_owned());
                }
                if !tg.detail_loaded && tg.detail_error.is_none() {
                    tw.push(t!("schema_compare.unsup_incomplete_detail").into_owned());
                }
                if let Some(err) = &tg.detail_error {
                    tw.push(t!("schema_compare.table_unread_tgt", msg = err).into_owned());
                }
                tables.push(TableCompare {
                    name: tg.name.clone(),
                    status: DiffStatus::OnlyTarget,
                    source: None,
                    target: Some((*tg).clone()),
                    items: single_side_items(tg, DiffStatus::OnlyTarget, uncertain),
                    risk: Some(RiskKind::DropTable),
                    uncertain,
                    warnings: tw,
                    skipped_sections: Vec::new(),
                });
            }
            (Some((_, s)), Some((_, tg))) => {
                let (tc, idx_cmp) = compare_table_pair(
                    &source.schema,
                    &target.schema,
                    source.dialect,
                    target.dialect,
                    source.is_mariadb,
                    target.is_mariadb,
                    source.caps,
                    target.caps,
                    s,
                    tg,
                );
                if idx_cmp {
                    any_indexes_compared = true;
                }
                tables.push(tc);
            }
            (None, None) => unreachable!(),
        }
    }

    SchemaCompare {
        source_schema: source.schema.clone(),
        target_schema: target.schema.clone(),
        source_is_mariadb: source.is_mariadb,
        target_is_mariadb: target.is_mariadb,
        source_version_known: source.version_known,
        target_version_known: target.version_known,
        indexes_compared: any_indexes_compared,
        tables,
        warnings,
        source_truncated: source.truncated,
        target_truncated: target.truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(name: &str, ty: &str) -> StructColumn {
        StructColumn {
            name: name.into(),
            type_name: ty.into(),
            nullable: true,
            default: None,
            primary_key: false,
            auto_increment: false,
            comment: None,
            extra: None,
        }
    }

    fn pk(name: &str, ty: &str) -> StructColumn {
        StructColumn {
            nullable: false,
            primary_key: true,
            ..col(name, ty)
        }
    }

    fn tbl(name: &str, columns: Vec<StructColumn>) -> TableDef {
        TableDef {
            name: name.into(),
            columns,
            indexes: Vec::new(),
            foreign_keys: Vec::new(),
            checks: Vec::new(),
            detail_loaded: true,
            fks_loaded: true,
            detail_error: None,
            detail_truncated: false,
        }
    }

    fn snap(schema: &str, tables: Vec<TableDef>) -> SchemaSnapshot {
        SchemaSnapshot {
            schema: schema.into(),
            tables,
            ..Default::default()
        }
    }

    #[test]
    fn same_tables_compare_equal_ignoring_case_and_spacing() {
        let a = snap(
            "dev",
            vec![tbl(
                "Users",
                vec![pk("ID", "INT"), col("Email", "VARCHAR( 255 )")],
            )],
        );
        let b = snap(
            "prod",
            vec![tbl(
                "users",
                vec![pk("id", "int"), col("email", "varchar(255)")],
            )],
        );
        let res = compare_schemas(&a, &b);
        assert_eq!(res.diff_table_count(), 0);
        assert_eq!(res.same_table_count(), 1);
    }

    #[test]
    fn compares_defaults_and_auto_increment() {
        let mut s_status = col("status", "varchar(20)");
        s_status.default = Some("'pending'".into());
        let mut t_status = col("status", "varchar(20)");
        t_status.default = Some("(('pending'))".into());
        let mut s_id = pk("id", "bigint");
        s_id.auto_increment = true;
        let t_id = pk("id", "bigint");
        let res = compare_schemas(
            &snap("s", vec![tbl("orders", vec![s_id, s_status])]),
            &snap("t", vec![tbl("orders", vec![t_id, t_status])]),
        );
        let tb = res.table("orders").unwrap();
        assert_eq!(tb.status, DiffStatus::Changed);
        assert_eq!(tb.diff_count(), 1);
        let id_item = tb.items.iter().find(|i| i.name == "id").unwrap();
        assert_eq!(id_item.status, DiffStatus::Changed);
        let status_item = tb.items.iter().find(|i| i.name == "status").unwrap();
        assert_eq!(status_item.status, DiffStatus::Same);
    }

    #[test]
    fn indexes_ignore_generated_names_and_pair_uniqueness_changes() {
        let mut s = tbl("customers", vec![pk("id", "bigint"), col("email", "text")]);
        s.indexes = vec![
            StructIndex {
                name: "customers_pkey".into(),
                columns: vec!["id".into()],
                unique: true,
                primary: true,
                kind: "btree".into(),
            },
            StructIndex {
                name: "uk_email".into(),
                columns: vec!["email".into()],
                unique: true,
                primary: false,
                kind: "btree".into(),
            },
        ];
        let mut t = tbl("customers", vec![pk("id", "bigint"), col("email", "text")]);
        t.indexes = vec![
            StructIndex {
                name: "PRIMARY".into(),
                columns: vec!["id".into()],
                unique: true,
                primary: true,
                kind: "btree".into(),
            },
            StructIndex {
                name: "idx_email".into(),
                columns: vec!["email".into()],
                unique: false,
                primary: false,
                kind: "btree".into(),
            },
        ];
        let res = compare_schemas(&snap("dev", vec![s]), &snap("prod", vec![t]));
        let tb = res.table("customers").unwrap();
        let idx_diffs: Vec<_> = tb
            .items
            .iter()
            .filter(|i| i.section == ItemSection::Index && i.is_diff())
            .collect();
        assert_eq!(idx_diffs.len(), 1);
        assert_eq!(idx_diffs[0].status, DiffStatus::Changed);
        assert_eq!(idx_diffs[0].risk, Some(RiskKind::UniqueIndex));
        assert!(!idx_diffs[0].default_selected());
    }

    #[test]
    fn foreign_keys_ignore_generated_names_and_self_schema_names() {
        let fk = |name: &str, schema: &str, on_del: &str| StructForeignKey {
            name: name.into(),
            schema: schema.into(),
            table: "orders".into(),
            columns: vec!["customer_id".into()],
            ref_schema: schema.into(),
            ref_table: "customers".into(),
            ref_columns: vec!["id".into()],
            on_delete: on_del.into(),
            on_update: "NO ACTION".into(),
        };
        let mut s = tbl("orders", vec![pk("id", "int"), col("customer_id", "int")]);
        s.foreign_keys = vec![fk("orders_fk0", "dev", "NO ACTION")];
        let mut t = tbl("orders", vec![pk("id", "int"), col("customer_id", "int")]);
        t.foreign_keys = vec![fk("FK__orders__cust__123", "prod", "NO ACTION")];
        let res = compare_schemas(&snap("dev", vec![s.clone()]), &snap("prod", vec![t]));
        assert_eq!(res.diff_table_count(), 0);

        // Changing ON DELETE registers as Changed, not drop+add.
        let mut t2 = tbl("orders", vec![pk("id", "int"), col("customer_id", "int")]);
        t2.foreign_keys = vec![fk("orders_customer_id_fkey", "prod", "CASCADE")];
        let res2 = compare_schemas(&snap("dev", vec![s]), &snap("prod", vec![t2]));
        let tb = res2.table("orders").unwrap();
        let fks: Vec<_> = tb
            .items
            .iter()
            .filter(|i| i.section == ItemSection::ForeignKey && i.is_diff())
            .collect();
        assert_eq!(fks.len(), 1);
        assert_eq!(fks[0].status, DiffStatus::Changed);
    }

    #[test]
    fn checks_ignore_auto_names_and_quoting() {
        let mut s = tbl("items", vec![col("qty", "int")]);
        s.checks = vec![StructCheck {
            name: "check_1".into(),
            expression: "CHECK ((`qty` > 0))".into(),
        }];
        let mut t = tbl("items", vec![col("qty", "int")]);
        t.checks = vec![StructCheck {
            name: "CK__items__qty__99".into(),
            expression: "qty > 0".into(),
        }];
        let res = compare_schemas(&snap("s", vec![s]), &snap("t", vec![t]));
        assert_eq!(res.diff_table_count(), 0);
    }

    #[test]
    fn risk_flags_and_narrowing_detection() {
        assert!(is_narrowing_type("varchar(500)", "varchar(200)"));
        assert!(!is_narrowing_type("varchar(200)", "varchar(500)"));
        assert!(is_narrowing_type("decimal(12,2)", "decimal(10,2)"));
        assert!(!is_narrowing_type("decimal(10,2)", "decimal(12,2)"));
        assert!(is_narrowing_type("bigint", "int"));
        assert!(!is_narrowing_type("int", "bigint"));
        assert!(!is_narrowing_type("varchar(100)", "text"));
        assert!(is_narrowing_type("text", "varchar(100)"));

        let mut req_no_def = col("code", "varchar(20)");
        req_no_def.nullable = false;
        let mut req_def = col("flag", "int");
        req_def.nullable = false;
        req_def.default = Some("0".into());

        let s = tbl("t", vec![req_no_def, req_def]);
        let t = tbl("t", vec![]);
        let res = compare_schemas(&snap("s", vec![s]), &snap("t", vec![t]));
        let tb = res.table("t").unwrap();
        let code = tb.items.iter().find(|i| i.name == "code").unwrap();
        let flag = tb.items.iter().find(|i| i.name == "flag").unwrap();
        assert_eq!(code.risk, Some(RiskKind::RequiredNoDefault));
        assert!(!code.default_selected());
        assert_eq!(flag.risk, None);
        assert!(flag.default_selected());
    }

    #[test]
    fn unread_and_truncated_tables_are_marked_uncertain() {
        let mut s_trunc = snap("s", vec![tbl("a", vec![pk("id", "int")])]);
        s_trunc.truncated = true;
        let t_full = snap(
            "t",
            vec![
                tbl("a", vec![pk("id", "int")]),
                tbl("b", vec![pk("id", "int")]),
            ],
        );
        let res = compare_schemas(&s_trunc, &t_full);
        let b = res.table("b").unwrap();
        assert!(b.uncertain);
        assert!(!b.default_selected());

        let mut t_err = tbl("a", vec![pk("id", "int")]);
        t_err.detail_loaded = false;
        t_err.fks_loaded = false;
        t_err.detail_error = Some("permission denied".into());
        let mut s_with_idx = tbl("a", vec![pk("id", "int")]);
        s_with_idx.indexes = vec![StructIndex {
            name: "ix_id".into(),
            columns: vec!["id".into()],
            unique: false,
            primary: false,
            kind: "btree".into(),
        }];
        let res2 = compare_schemas(&snap("s", vec![s_with_idx]), &snap("t", vec![t_err]));
        let a = res2.table("a").unwrap();
        assert!(a.uncertain);
        assert!(!a.warnings.is_empty());
        assert!(a.skipped_sections.contains(&ItemSection::Index));
        assert!(a.items.iter().all(|i| i.section == ItemSection::Column));
        assert_eq!(a.diff_count(), 0);
    }

    #[test]
    fn report_includes_groups_and_warnings() {
        let s = snap(
            "dev",
            vec![
                tbl("coupons", vec![pk("id", "bigint")]),
                tbl(
                    "orders",
                    vec![pk("id", "bigint"), col("amount", "decimal(12,2)")],
                ),
            ],
        );
        let t = snap(
            "prod",
            vec![
                tbl(
                    "orders",
                    vec![pk("id", "bigint"), col("amount", "decimal(10,2)")],
                ),
                tbl("old_orders", vec![pk("id", "bigint")]),
            ],
        );
        let text = compare_schemas(&s, &t).report("dev", "prod");
        assert!(text.contains("+ coupons"));
        assert!(text.contains("~ orders"));
        assert!(text.contains("- old_orders"));
    }

    #[test]
    fn narrowing_type_handles_scale_gt_precision_without_panic() {
        assert!(!is_narrowing_type("NUMBER(5,10)", "NUMBER(6,10)"));
        assert!(is_narrowing_type("NUMBER(6,10)", "NUMBER(5,10)"));
        assert!(!is_narrowing_type("NUMBER(10,-2)", "NUMBER(12,-2)"));
    }

    #[test]
    fn index_kind_differences_are_detected() {
        let mut s = tbl("docs", vec![pk("id", "int"), col("body", "text")]);
        s.indexes = vec![StructIndex {
            name: "ix_body".into(),
            columns: vec!["body".into()],
            unique: false,
            primary: false,
            kind: "FULLTEXT".into(),
        }];
        let mut t = tbl("docs", vec![pk("id", "int"), col("body", "text")]);
        t.indexes = vec![StructIndex {
            name: "ix_body".into(),
            columns: vec!["body".into()],
            unique: false,
            primary: false,
            kind: "BTREE".into(),
        }];
        let res = compare_schemas(&snap("s", vec![s]), &snap("t", vec![t]));
        let tb = res.table("docs").unwrap();
        assert_eq!(tb.status, DiffStatus::Changed);
    }

    #[test]
    fn pg_serial_nextval_sequence_names_do_not_diff() {
        let mut s_id = pk("id", "integer");
        s_id.auto_increment = true;
        s_id.default = Some("nextval('src_orders_id_seq'::regclass)".into());
        let mut t_id = pk("id", "integer");
        t_id.auto_increment = true;
        t_id.default = Some("nextval('tgt_orders_id_seq'::regclass)".into());
        let res = compare_schemas(
            &snap("src", vec![tbl("orders", vec![s_id])]),
            &snap("tgt", vec![tbl("orders", vec![t_id])]),
        );
        assert_eq!(res.diff_table_count(), 0);
    }

    #[test]
    fn column_comments_are_compared() {
        let mut s_c = col("note", "text");
        s_c.comment = Some("new note".into());
        let mut t_c = col("note", "text");
        t_c.comment = Some("old note".into());
        let res = compare_schemas(
            &snap("s", vec![tbl("t", vec![s_c])]),
            &snap("t", vec![tbl("t", vec![t_c])]),
        );
        assert_eq!(res.table("t").unwrap().status, DiffStatus::Changed);
    }

    #[test]
    fn mysql_vs_mariadb_defaults_compare_equal() {
        let mut s_c = col("status", "varchar(20)");
        s_c.default = Some("pending".into());
        let mut t_c = col("status", "varchar(20)");
        t_c.default = Some("'pending'".into());
        let mut src = snap("s", vec![tbl("t", vec![s_c])]);
        src.dialect = Some(Dialect::Mysql);
        src.is_mariadb = false;
        let mut tgt = snap("t", vec![tbl("t", vec![t_c])]);
        tgt.dialect = Some(Dialect::Mysql);
        tgt.is_mariadb = true;
        let res = compare_schemas(&src, &tgt);
        assert_eq!(
            res.diff_table_count(),
            0,
            "MySQL unquoted 'pending' and MariaDB quoted ''pending'' should match"
        );
    }

    #[test]
    fn type_family_change_uses_distinct_warning() {
        assert_eq!(
            type_change_risk("INTEGER", "REAL"),
            Some(RiskKind::ChangeTypeFamily)
        );
        assert_eq!(
            type_change_risk("VARCHAR(200)", "VARCHAR(50)"),
            Some(RiskKind::NarrowType)
        );
        assert_ne!(
            RiskKind::ChangeTypeFamily.warning_text(),
            RiskKind::NarrowType.warning_text()
        );
    }
}
