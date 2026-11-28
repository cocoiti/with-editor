//! 表のツール（`set_cells`・`insert_rows`・`delete_rows`・`insert_columns`・`delete_columns`。`docs/spec/mcp.md` の
//! 「表のツールの細部」）の入力の検査と、今の表での照合と変更の決め方。
//!
//! 位置は行・列の番号で指し、指した場所の今の値を照合してから書く（`docs/adr/2026-11-28-mcp-table-position-value-check.md`）。
//! 入力の形の検査（`INVALID_ARGUMENT`）は文書を探す前に、`OUT_OF_RANGE` → 今の表に依る `INVALID_ARGUMENT` →
//! `VALUE_MISMATCH` の順の検査は文書のロックを取ったまま、今の表（[`Table`]）に対して行う。
//! 変更のテキストへの書き方は [`crate::table`]。

use std::collections::HashSet;

use rmcp::model::JsonObject;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::{ErrorCode, ToolError, invalid_argument, path_arg, tool_error};
use crate::table::{Change, Table, TableError};

/// `set_cells`・`insert_rows`・`delete_rows` で 1 回に渡せる最大の数（セル・行）。
pub const MAX_TABLE_ROWS_PER_CALL: usize = 1000;

/// `insert_columns`・`delete_columns` で 1 回に渡せる最大の列の数。
pub const MAX_TABLE_COLUMNS_PER_CALL: usize = 100;

/// 表のツールの `at`。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TableAtInput {
    /// 先頭（1 行目・1 列目の前）。
    Start,
    /// 末尾（最後の行・最後の列の後ろ）。
    End,
}

/// `set_cells` の 1 つのセル。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CellInput {
    /// 行の番号（read_table で読んだ番号。1 から）。
    #[schemars(range(min = 1))]
    pub row: u64,
    /// 列の番号（1 から）。
    #[schemars(range(min = 1))]
    pub column: u64,
    /// そのセルの今の値。完全に一致するときだけ書く。
    pub old_value: String,
    /// 新しい値。
    pub value: String,
}

/// `set_cells` の入力（`inputSchema` を示すためのもの。検査は [`SetCellsArgs`] で行う）。
#[derive(Debug, JsonSchema)]
pub struct SetCellsInput {
    /// 表の文書（.csv・.tsv）のファイルの絶対パス。
    pub path: String,
    /// 書き換えるセル（1〜1000 個）。同じセルを 2 回指せない。
    #[schemars(length(min = 1, max = 1000))]
    pub cells: Vec<CellInput>,
}

/// 行の指定（番号と今の値の並び）。
#[derive(Debug, JsonSchema)]
pub struct RowRefInput {
    /// 行の番号（read_table で読んだ番号。1 から）。
    #[schemars(range(min = 1))]
    pub row: u64,
    /// その行の今のセルの値の並び（read_table の rows の 1 行）。
    pub values: Vec<String>,
}

/// `insert_rows` の入力。位置は `at`・`before`・`after` のうちちょうど 1 つ。
#[derive(Debug, JsonSchema)]
pub struct InsertRowsInput {
    /// 表の文書（.csv・.tsv）のファイルの絶対パス。
    pub path: String,
    /// 入れる行（行ごとのセルの値の配列。1〜1000 行）。上から順に入れ、各行は columnCount まで空のセルで埋める。
    #[schemars(length(min = 1, max = 1000))]
    pub rows: Vec<Vec<String>>,
    /// `start` なら 1 行目の前、`end` なら最後の行の後ろに入れる。
    pub at: Option<TableAtInput>,
    /// この行の前に入れる。
    pub before: Option<RowRefInput>,
    /// この行の後ろに入れる。
    pub after: Option<RowRefInput>,
}

/// `delete_rows` の入力。
#[derive(Debug, JsonSchema)]
pub struct DeleteRowsInput {
    /// 表の文書（.csv・.tsv）のファイルの絶対パス。
    pub path: String,
    /// 消す行（1〜1000 個）。番号はどれも呼び出しの前の表での番号で、同じ行を 2 回指せない。
    #[schemars(length(min = 1, max = 1000))]
    pub rows: Vec<RowRefInput>,
}

/// 列の指定（番号と 1 行目の今の値）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ColumnRefInput {
    /// 列の番号（read_table で読んだ番号。1 から）。
    #[schemars(range(min = 1))]
    pub column: u64,
    /// その列の 1 行目の今の値。
    pub first_row_value: String,
}

/// `insert_columns` の入力。位置は `at`・`before`・`after` のうちちょうど 1 つ。
#[derive(Debug, JsonSchema)]
pub struct InsertColumnsInput {
    /// 表の文書（.csv・.tsv）のファイルの絶対パス。
    pub path: String,
    /// 入れる列（列ごとの、1 行目から下への値の配列。1〜100 列）。左から順に入れ、値の足りない行は空にする。
    #[schemars(length(min = 1, max = 100))]
    pub columns: Vec<Vec<String>>,
    /// `start` なら 1 列目の前、`end` なら最後の列の後ろに入れる。
    pub at: Option<TableAtInput>,
    /// この列の前に入れる。
    pub before: Option<ColumnRefInput>,
    /// この列の後ろに入れる。
    pub after: Option<ColumnRefInput>,
}

/// `delete_columns` の入力。
#[derive(Debug, JsonSchema)]
pub struct DeleteColumnsInput {
    /// 表の文書（.csv・.tsv）のファイルの絶対パス。
    pub path: String,
    /// 消す列（1〜100 個）。番号はどれも呼び出しの前の表での番号で、同じ列を 2 回指せない。
    #[schemars(length(min = 1, max = 100))]
    pub columns: Vec<ColumnRefInput>,
}

/// `set_cells`・`insert_rows` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RowsEditOutput {
    /// 編集の ID（`edit-{番号}`）。
    pub edit_id: String,
    /// 書いた・入れた行の最初の番号（呼び出しの後の表で）。
    pub start_row: usize,
    /// 書いた・入れた行の最後の番号（呼び出しの後の表で）。
    pub end_row: usize,
}

/// `insert_columns` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ColumnsEditOutput {
    /// 編集の ID（`edit-{番号}`）。
    pub edit_id: String,
    /// 入れた列の最初の番号（呼び出しの後の表で）。
    pub start_column: usize,
    /// 入れた列の最後の番号（呼び出しの後の表で）。
    pub end_column: usize,
}

/// `delete_rows`・`delete_columns` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteEditOutput {
    /// 編集の ID（`edit-{番号}`）。
    pub edit_id: String,
    /// 消した行・列の数。
    pub deleted_count: usize,
}

/// 今の表に対して決めた変更と、結果に返す番号。
pub(super) struct Plan<T> {
    pub changes: Vec<Change>,
    pub result: T,
}

/// 検査した行の指定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RowRef {
    pub row: usize,
    pub values: Vec<String>,
}

/// 検査した列の指定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ColumnRef {
    pub column: usize,
    pub first_row_value: String,
}

/// 検査した `insert_rows`・`insert_columns` の位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TablePosition<R> {
    Start,
    End,
    Before(R),
    After(R),
}

/// 検査した `set_cells` の 1 つのセル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CellEdit {
    pub row: usize,
    pub column: usize,
    pub old_value: String,
    pub value: String,
}

/// 検査した `set_cells` の入力。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct SetCellsArgs {
    pub path: String,
    pub cells: Vec<CellEdit>,
}

impl SetCellsArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = path_arg(args)?;
        let items = array_arg(args, "cells", MAX_TABLE_ROWS_PER_CALL)?;
        let mut cells = Vec::with_capacity(items.len());
        let mut seen = HashSet::new();
        for (index, item) in items.iter().enumerate() {
            let name = format!("cells の {} つ目", index + 1);
            let object = object_item(item, &name)?;
            let cell = CellEdit {
                row: number_field(object, &name, "row")?,
                column: number_field(object, &name, "column")?,
                old_value: string_field(object, &name, "oldValue")?,
                value: string_field(object, &name, "value")?,
            };
            if !seen.insert((cell.row, cell.column)) {
                return Err(invalid_argument(format!(
                    "cells で同じセル（{} 行 {} 列）を 2 回指しています。1 つのセルは 1 回だけ指定してください。",
                    cell.row, cell.column
                )));
            }
            cells.push(cell);
        }
        Ok(Self { path, cells })
    }

    /// 今の表で照合し、セルを書き換える変更と、書いたセルの行の最小と最大を決める。
    pub fn plan(&self, table: &Table) -> Result<Plan<(usize, usize)>, ToolError> {
        for cell in &self.cells {
            check_row(table, cell.row)?;
            check_column(table, cell.column)?;
        }
        let values = table.values();
        for cell in &self.cells {
            let current = &values[cell.row - 1][cell.column - 1];
            if *current != cell.old_value {
                return Err(value_mismatch(format!(
                    "{} 行 {} 列の今の値は「{current}」で、oldValue「{}」と違います。",
                    cell.row, cell.column, cell.old_value
                )));
            }
        }
        let targets: Vec<(usize, usize, &str)> = self
            .cells
            .iter()
            .map(|cell| (cell.row, cell.column, cell.value.as_str()))
            .collect();
        let changes = table.set_cells(&targets).map_err(internal)?;
        let rows = self.cells.iter().map(|cell| cell.row);
        let start = rows.clone().min().unwrap_or(1);
        let end = rows.max().unwrap_or(1);
        Ok(Plan {
            changes,
            result: (start, end),
        })
    }
}

/// 検査した `insert_rows` の入力。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct InsertRowsArgs {
    pub path: String,
    pub rows: Vec<Vec<String>>,
    pub position: TablePosition<RowRef>,
}

impl InsertRowsArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = path_arg(args)?;
        let items = array_arg(args, "rows", MAX_TABLE_ROWS_PER_CALL)?;
        let rows = items
            .iter()
            .enumerate()
            .map(|(index, item)| strings_item(item, &format!("rows の {} つ目", index + 1)))
            .collect::<Result<_, _>>()?;
        let position = position_arg(args, row_ref)?;
        Ok(Self {
            path,
            rows,
            position,
        })
    }

    /// 今の表で照合し、行を入れる変更と、入れたあとの表での入れた行の範囲を決める。
    pub fn plan(&self, table: &Table) -> Result<Plan<(usize, usize)>, ToolError> {
        if let TablePosition::Before(target) | TablePosition::After(target) = &self.position {
            check_row(table, target.row)?;
        }
        if table.column_count > 0 {
            for (index, row) in self.rows.iter().enumerate() {
                if row.len() > table.column_count {
                    return Err(invalid_argument(format!(
                        "rows の {} つ目の行のセルの数（{}）が今の columnCount（{}）より多いです。列を足すときは insert_columns を使ってください。",
                        index + 1,
                        row.len(),
                        table.column_count
                    )));
                }
            }
        }
        let at = match &self.position {
            TablePosition::Start => 1,
            TablePosition::End => table.row_count() + 1,
            TablePosition::Before(target) => {
                check_row_values(table, target)?;
                target.row
            }
            TablePosition::After(target) => {
                check_row_values(table, target)?;
                target.row + 1
            }
        };
        let changes = table.insert_rows(at, &self.rows).map_err(internal)?;
        Ok(Plan {
            changes,
            result: (at, at + self.rows.len() - 1),
        })
    }
}

/// 検査した `delete_rows` の入力。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct DeleteRowsArgs {
    pub path: String,
    pub rows: Vec<RowRef>,
}

impl DeleteRowsArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = path_arg(args)?;
        let items = array_arg(args, "rows", MAX_TABLE_ROWS_PER_CALL)?;
        let mut rows = Vec::with_capacity(items.len());
        let mut seen = HashSet::new();
        for (index, item) in items.iter().enumerate() {
            let row = row_ref(item, &format!("rows の {} つ目", index + 1))?;
            if !seen.insert(row.row) {
                return Err(invalid_argument(format!(
                    "rows で同じ行（{}）を 2 回指しています。1 つの行は 1 回だけ指定してください。",
                    row.row
                )));
            }
            rows.push(row);
        }
        Ok(Self { path, rows })
    }

    /// 今の表で照合し、行を消す変更と、消した行の数を決める。
    pub fn plan(&self, table: &Table) -> Result<Plan<usize>, ToolError> {
        for target in &self.rows {
            check_row(table, target.row)?;
        }
        for target in &self.rows {
            check_row_values(table, target)?;
        }
        let rows: Vec<usize> = self.rows.iter().map(|target| target.row).collect();
        let changes = table.delete_rows(&rows).map_err(internal)?;
        Ok(Plan {
            changes,
            result: rows.len(),
        })
    }
}

/// 検査した `insert_columns` の入力。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct InsertColumnsArgs {
    pub path: String,
    pub columns: Vec<Vec<String>>,
    pub position: TablePosition<ColumnRef>,
}

impl InsertColumnsArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = path_arg(args)?;
        let items = array_arg(args, "columns", MAX_TABLE_COLUMNS_PER_CALL)?;
        let columns = items
            .iter()
            .enumerate()
            .map(|(index, item)| strings_item(item, &format!("columns の {} つ目", index + 1)))
            .collect::<Result<_, _>>()?;
        let position = position_arg(args, column_ref)?;
        Ok(Self {
            path,
            columns,
            position,
        })
    }

    /// 今の表で照合し、列を入れる変更と、入れたあとの表での入れた列の範囲を決める。
    pub fn plan(&self, table: &Table) -> Result<Plan<(usize, usize)>, ToolError> {
        if let TablePosition::Before(target) | TablePosition::After(target) = &self.position {
            check_column(table, target.column)?;
        }
        if table.row_count() == 0 {
            return Err(invalid_argument(
                "0 行の表には列を入れられません。先に insert_rows で行を入れてください。",
            ));
        }
        for (index, column) in self.columns.iter().enumerate() {
            if column.len() > table.row_count() {
                return Err(invalid_argument(format!(
                    "columns の {} つ目の列の値の数（{}）が今の rowCount（{}）より多いです。行を足すときは insert_rows を使ってください。",
                    index + 1,
                    column.len(),
                    table.row_count()
                )));
            }
        }
        let at = match &self.position {
            TablePosition::Start => 1,
            TablePosition::End => table.column_count + 1,
            TablePosition::Before(target) => {
                check_first_row_value(table, target)?;
                target.column
            }
            TablePosition::After(target) => {
                check_first_row_value(table, target)?;
                target.column + 1
            }
        };
        let changes = table.insert_columns(at, &self.columns).map_err(internal)?;
        Ok(Plan {
            changes,
            result: (at, at + self.columns.len() - 1),
        })
    }
}

/// 検査した `delete_columns` の入力。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct DeleteColumnsArgs {
    pub path: String,
    pub columns: Vec<ColumnRef>,
}

impl DeleteColumnsArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = path_arg(args)?;
        let items = array_arg(args, "columns", MAX_TABLE_COLUMNS_PER_CALL)?;
        let mut columns = Vec::with_capacity(items.len());
        let mut seen = HashSet::new();
        for (index, item) in items.iter().enumerate() {
            let column = column_ref(item, &format!("columns の {} つ目", index + 1))?;
            if !seen.insert(column.column) {
                return Err(invalid_argument(format!(
                    "columns で同じ列（{}）を 2 回指しています。1 つの列は 1 回だけ指定してください。",
                    column.column
                )));
            }
            columns.push(column);
        }
        Ok(Self { path, columns })
    }

    /// 今の表で照合し、列を消す変更と、消した列の数を決める。
    pub fn plan(&self, table: &Table) -> Result<Plan<usize>, ToolError> {
        for target in &self.columns {
            check_column(table, target.column)?;
        }
        if self.columns.len() >= table.column_count {
            return Err(invalid_argument(format!(
                "列をすべては消せません（今の columnCount は {}）。少なくとも 1 列を残してください。",
                table.column_count
            )));
        }
        for target in &self.columns {
            check_first_row_value(table, target)?;
        }
        let columns: Vec<usize> = self.columns.iter().map(|target| target.column).collect();
        let changes = table.delete_columns(&columns).map_err(internal)?;
        Ok(Plan {
            changes,
            result: columns.len(),
        })
    }
}

/// 行の番号が今の表にあるか。
fn check_row(table: &Table, row: usize) -> Result<(), ToolError> {
    let row_count = table.row_count();
    if row > row_count {
        return Err(tool_error(
            ErrorCode::OutOfRange,
            format!(
                "行 {row} はありません（今の rowCount は {row_count}）。行を足すときは insert_rows を使ってください。"
            ),
        ));
    }
    Ok(())
}

/// 列の番号が今の表にあるか（0 行の表の columnCount は 0）。
fn check_column(table: &Table, column: usize) -> Result<(), ToolError> {
    let column_count = table.column_count;
    if column > column_count {
        return Err(tool_error(
            ErrorCode::OutOfRange,
            format!(
                "列 {column} はありません（今の columnCount は {column_count}）。列を足すときは insert_columns を使ってください。"
            ),
        ));
    }
    Ok(())
}

/// 行の今の値の並び（columnCount まで埋めたもの）と `values` を、同じ長さまで空の文字列で埋めて比べる。
fn check_row_values(table: &Table, target: &RowRef) -> Result<(), ToolError> {
    // 照合する行だけの値を作る（表全体の値を作ると、行の数だけ呼ぶ delete_rows で重くなる）。
    let current = &table.row_values(target.row).ok_or_else(|| {
        internal(TableError::RowOutOfRange {
            row: target.row,
            row_count: table.row_count(),
        })
    })?;
    let len = current.len().max(target.values.len());
    let padded = |values: &[String]| {
        let mut values = values.to_vec();
        values.resize(len, String::new());
        values
    };
    if padded(current) != padded(&target.values) {
        return Err(value_mismatch(format!(
            "{} 行の今の値は{}で、values{}と違います。",
            target.row,
            quoted(current),
            quoted(&target.values)
        )));
    }
    Ok(())
}

/// 列の 1 行目の今の値（セルがなければ空の文字列）と `firstRowValue` を比べる。
fn check_first_row_value(table: &Table, target: &ColumnRef) -> Result<(), ToolError> {
    let current = table
        .rows
        .first()
        .and_then(|row| row.cells.get(target.column - 1))
        .map_or("", |cell| cell.value.as_str());
    if current != target.first_row_value {
        return Err(value_mismatch(format!(
            "{} 列の 1 行目の今の値は「{current}」で、firstRowValue「{}」と違います。",
            target.column, target.first_row_value
        )));
    }
    Ok(())
}

/// 値の並びを「a」「b」の形にする。空の並びは「」。
fn quoted(values: &[String]) -> String {
    if values.is_empty() {
        return "「」".to_owned();
    }
    values.iter().map(|value| format!("「{value}」")).collect()
}

fn value_mismatch(message: String) -> ToolError {
    tool_error(
        ErrorCode::ValueMismatch,
        format!("{message}read_table で読み直してください。"),
    )
}

/// 検査を済ませた後の表の操作は失敗しない。失敗したら、その理由を `INVALID_ARGUMENT` で返す。
fn internal(error: crate::table::TableError) -> ToolError {
    invalid_argument(format!("表を書き換えられません: {error:?}"))
}

/// 配列の入力を取り出す。1 個以上 `max` 個以下でなければエラー。
fn array_arg<'a>(args: &'a JsonObject, name: &str, max: usize) -> Result<&'a [Value], ToolError> {
    match args.get(name) {
        None | Some(Value::Null) => Err(invalid_argument(format!("{name} がありません。"))),
        Some(Value::Array(items)) if (1..=max).contains(&items.len()) => Ok(items),
        Some(Value::Array(items)) => Err(invalid_argument(format!(
            "{name} は 1〜{max} 個の配列で指定してください（今は {} 個）。",
            items.len()
        ))),
        Some(other) => Err(invalid_argument(format!(
            "{name} は配列で指定してください: {other}"
        ))),
    }
}

fn object_item<'a>(item: &'a Value, name: &str) -> Result<&'a JsonObject, ToolError> {
    item.as_object()
        .ok_or_else(|| invalid_argument(format!("{name} はオブジェクトで指定してください: {item}")))
}

/// 文字列の配列の入力。各値の `\r\n` を `\n` にする。
fn strings_item(item: &Value, name: &str) -> Result<Vec<String>, ToolError> {
    let Value::Array(values) = item else {
        return Err(invalid_argument(format!(
            "{name} は文字列の配列で指定してください: {item}"
        )));
    };
    values
        .iter()
        .map(|value| match value {
            Value::String(text) => Ok(text.replace("\r\n", "\n")),
            other => Err(invalid_argument(format!(
                "{name} の値は文字列で指定してください: {other}"
            ))),
        })
        .collect()
}

/// オブジェクトの `field` の 1 以上の整数。
fn number_field(object: &JsonObject, name: &str, field: &str) -> Result<usize, ToolError> {
    let value = object.get(field).unwrap_or(&Value::Null);
    value
        .as_u64()
        .filter(|n| *n >= 1)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| {
            invalid_argument(format!(
                "{name} の {field} は 1 以上の整数で指定してください: {value}"
            ))
        })
}

/// オブジェクトの `field` の文字列（`\r\n` を `\n` にする）。
fn string_field(object: &JsonObject, name: &str, field: &str) -> Result<String, ToolError> {
    match object.get(field) {
        None | Some(Value::Null) => Err(invalid_argument(format!(
            "{name} の {field} がありません。"
        ))),
        Some(Value::String(text)) => Ok(text.replace("\r\n", "\n")),
        Some(other) => Err(invalid_argument(format!(
            "{name} の {field} は文字列で指定してください: {other}"
        ))),
    }
}

fn row_ref(item: &Value, name: &str) -> Result<RowRef, ToolError> {
    let object = object_item(item, name)?;
    let values = match object.get("values") {
        None | Some(Value::Null) => {
            return Err(invalid_argument(format!("{name} の values がありません。")));
        }
        Some(values) => strings_item(values, &format!("{name} の values"))?,
    };
    Ok(RowRef {
        row: number_field(object, name, "row")?,
        values,
    })
}

fn column_ref(item: &Value, name: &str) -> Result<ColumnRef, ToolError> {
    let object = object_item(item, name)?;
    Ok(ColumnRef {
        column: number_field(object, name, "column")?,
        first_row_value: string_field(object, name, "firstRowValue")?,
    })
}

/// 表のツールの位置の入力の名前。エラーの文に出す順。
const POSITION_NAMES: [&str; 3] = ["at", "before", "after"];

/// 位置（`at`・`before`・`after` のちょうど 1 つ）を取り出す。`before`・`after` の中身は `target` で読む。
fn position_arg<R>(
    args: &JsonObject,
    target: impl Fn(&Value, &str) -> Result<R, ToolError>,
) -> Result<TablePosition<R>, ToolError> {
    let given: Vec<&str> = POSITION_NAMES
        .into_iter()
        .filter(|name| !matches!(args.get(*name), None | Some(Value::Null)))
        .collect();
    let name = match given.as_slice() {
        [name] => *name,
        [] => {
            return Err(invalid_argument(
                "位置がありません。at・before・after のうちちょうど 1 つを指定してください。",
            ));
        }
        many => {
            return Err(invalid_argument(format!(
                "{} を同時に指定できません。位置はちょうど 1 つにしてください。",
                many.join(" と ")
            )));
        }
    };
    let value = &args[name];
    match name {
        "at" => match value.as_str() {
            Some("start") => Ok(TablePosition::Start),
            Some("end") => Ok(TablePosition::End),
            _ => Err(invalid_argument(format!(
                "at は \"start\" か \"end\" で指定してください: {value}"
            ))),
        },
        "before" => Ok(TablePosition::Before(target(value, name)?)),
        _ => Ok(TablePosition::After(target(value, name)?)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::{Delimiter, apply, parse};
    use serde_json::json;

    const FRUITS: &str = "名前,数\nりんご,3\nみかん,5\n";

    fn object(value: Value) -> JsonObject {
        value.as_object().cloned().unwrap()
    }

    fn table(content: &str) -> Table {
        parse(content, Delimiter::Comma)
    }

    #[test]
    fn set_cells_checks_old_values_all_or_nothing() {
        let args = SetCellsArgs::parse(&object(json!({"path": "/a.csv", "cells": [
            {"row": 2, "column": 2, "oldValue": "3", "value": "4"},
            {"row": 3, "column": 2, "oldValue": "5", "value": "6\r\n"},
        ]})))
        .unwrap();
        let plan = args.plan(&table(FRUITS)).unwrap();
        assert_eq!(
            apply(FRUITS, &plan.changes),
            "名前,数\nりんご,4\nみかん,\"6\n\"\n"
        );
        assert_eq!(plan.result, (2, 3));

        let args = SetCellsArgs::parse(&object(json!({"path": "/a.csv", "cells": [
            {"row": 2, "column": 2, "oldValue": "3", "value": "4"},
            {"row": 3, "column": 1, "oldValue": "りんご", "value": "x"},
        ]})))
        .unwrap();
        assert_eq!(
            args.plan(&table(FRUITS)).err().unwrap(),
            "VALUE_MISMATCH: 3 行 1 列の今の値は「みかん」で、oldValue「りんご」と違います。read_table で読み直してください。"
        );
    }

    #[test]
    fn set_cells_short_row_cells_are_empty() {
        let args = SetCellsArgs::parse(&object(json!({"path": "/a.csv", "cells": [
            {"row": 2, "column": 3, "oldValue": "", "value": "z"},
        ]})))
        .unwrap();
        let plan = args.plan(&table("a,b,c\nx\n")).unwrap();
        assert_eq!(apply("a,b,c\nx\n", &plan.changes), "a,b,c\nx,,z\n");
    }

    #[test]
    fn out_of_range_comes_before_value_mismatch() {
        let args = SetCellsArgs::parse(&object(json!({"path": "/a.csv", "cells": [
            {"row": 2, "column": 2, "oldValue": "x", "value": "4"},
            {"row": 10, "column": 1, "oldValue": "", "value": "4"},
        ]})))
        .unwrap();
        assert_eq!(
            args.plan(&table(FRUITS)).err().unwrap(),
            "OUT_OF_RANGE: 行 10 はありません（今の rowCount は 3）。行を足すときは insert_rows を使ってください。"
        );
        let args = SetCellsArgs::parse(&object(json!({"path": "/a.csv", "cells": [
            {"row": 1, "column": 5, "oldValue": "", "value": "4"},
        ]})))
        .unwrap();
        assert_eq!(
            args.plan(&table(FRUITS)).err().unwrap(),
            "OUT_OF_RANGE: 列 5 はありません（今の columnCount は 2）。列を足すときは insert_columns を使ってください。"
        );
    }

    #[test]
    fn set_cells_rejects_bad_shapes() {
        let error = |value| SetCellsArgs::parse(&object(value)).unwrap_err();
        assert!(
            error(json!({"path": "/a.csv", "cells": []}))
                .starts_with("INVALID_ARGUMENT: cells は 1〜1000 個")
        );
        assert!(
            error(json!({"path": "/a.csv"})).starts_with("INVALID_ARGUMENT: cells がありません")
        );
        let many: Vec<Value> = (1..=1001)
            .map(|row| json!({"row": row, "column": 1, "oldValue": "", "value": ""}))
            .collect();
        assert!(
            error(json!({"path": "/a.csv", "cells": many}))
                .starts_with("INVALID_ARGUMENT: cells は 1〜1000 個")
        );
        assert!(
            error(json!({"path": "/a.csv", "cells": [{"row": 0, "column": 1, "oldValue": "", "value": ""}]}))
                .starts_with("INVALID_ARGUMENT: cells の 1 つ目 の row は 1 以上の整数")
        );
        assert!(
            error(json!({"path": "/a.csv", "cells": [{"row": 1, "column": 1.5, "oldValue": "", "value": ""}]}))
                .starts_with("INVALID_ARGUMENT: cells の 1 つ目 の column は 1 以上の整数")
        );
        assert!(
            error(json!({"path": "/a.csv", "cells": [{"row": 1, "column": 1, "oldValue": 3, "value": ""}]}))
                .starts_with("INVALID_ARGUMENT: cells の 1 つ目 の oldValue は文字列")
        );
        assert!(
            error(json!({"path": "/a.csv", "cells": [
                {"row": 1, "column": 1, "oldValue": "", "value": ""},
                {"row": 1, "column": 1, "oldValue": "", "value": "x"},
            ]}))
            .starts_with("INVALID_ARGUMENT: cells で同じセル（1 行 1 列）を 2 回")
        );
    }

    #[test]
    fn insert_rows_checks_the_row_and_reports_the_range() {
        let parse = |value| InsertRowsArgs::parse(&object(value)).unwrap();
        let args = parse(
            json!({"path": "/a.csv", "rows": [["ぶどう", "7"], ["もも"]],
            "after": {"row": 2, "values": ["りんご", "3"]}}),
        );
        let plan = args.plan(&table(FRUITS)).unwrap();
        assert_eq!(
            apply(FRUITS, &plan.changes),
            "名前,数\nりんご,3\nぶどう,7\nもも,\nみかん,5\n"
        );
        assert_eq!(plan.result, (3, 4));

        let args = parse(json!({"path": "/a.csv", "rows": [["x"]], "at": "start"}));
        assert_eq!(args.plan(&table(FRUITS)).unwrap().result, (1, 1));
        let args = parse(
            json!({"path": "/a.csv", "rows": [["x"]], "before": {"row": 3, "values": ["みかん", "5", ""]}}),
        );
        assert_eq!(args.plan(&table(FRUITS)).unwrap().result, (3, 3));

        let args = parse(
            json!({"path": "/a.csv", "rows": [["x"]], "before": {"row": 3, "values": ["みかん"]}}),
        );
        assert_eq!(
            args.plan(&table(FRUITS)).err().unwrap(),
            "VALUE_MISMATCH: 3 行の今の値は「みかん」「5」で、values「みかん」と違います。read_table で読み直してください。"
        );
        let args = parse(json!({"path": "/a.csv", "rows": [["a", "b", "c"]], "at": "end"}));
        assert_eq!(
            args.plan(&table(FRUITS)).err().unwrap(),
            "INVALID_ARGUMENT: rows の 1 つ目の行のセルの数（3）が今の columnCount（2）より多いです。列を足すときは insert_columns を使ってください。"
        );
        // 0 行の表は at だけ。
        let args = parse(json!({"path": "/a.csv", "rows": [["a", "b", "c"], ["d"]], "at": "end"}));
        let plan = args.plan(&table("")).unwrap();
        assert_eq!(apply("", &plan.changes), "a,b,c\nd,,\n");
        let args =
            parse(json!({"path": "/a.csv", "rows": [["a"]], "after": {"row": 1, "values": []}}));
        assert!(
            args.plan(&table(""))
                .err()
                .unwrap()
                .starts_with("OUT_OF_RANGE: 行 1 はありません（今の rowCount は 0）")
        );
    }

    #[test]
    fn insert_rows_reject_bad_positions() {
        let error = |value| InsertRowsArgs::parse(&object(value)).unwrap_err();
        assert!(
            error(json!({"path": "/a.csv", "rows": [[]]}))
                .starts_with("INVALID_ARGUMENT: 位置がありません。")
        );
        assert_eq!(
            error(
                json!({"path": "/a.csv", "rows": [[]], "at": "end", "after": {"row": 1, "values": []}})
            ),
            "INVALID_ARGUMENT: at と after を同時に指定できません。位置はちょうど 1 つにしてください。"
        );
        assert_eq!(
            error(json!({"path": "/a.csv", "rows": [[]], "at": "middle"})),
            "INVALID_ARGUMENT: at は \"start\" か \"end\" で指定してください: \"middle\""
        );
        assert!(
            error(json!({"path": "/a.csv", "rows": [[1]], "at": "end"}))
                .starts_with("INVALID_ARGUMENT: rows の 1 つ目 の値は文字列")
        );
        assert!(
            error(json!({"path": "/a.csv", "rows": ["a"], "at": "end"}))
                .starts_with("INVALID_ARGUMENT: rows の 1 つ目 は文字列の配列")
        );
        assert!(
            error(json!({"path": "/a.csv", "rows": [[]], "before": {"row": 1}}))
                .starts_with("INVALID_ARGUMENT: before の values がありません")
        );
    }

    #[test]
    fn delete_rows_checks_every_row_before_deleting() {
        let parse = |value| DeleteRowsArgs::parse(&object(value));
        let args = parse(json!({"path": "/a.csv", "rows": [
            {"row": 3, "values": ["みかん", "5"]}, {"row": 2, "values": ["りんご", "3"]}]}))
        .unwrap();
        let plan = args.plan(&table(FRUITS)).unwrap();
        assert_eq!(apply(FRUITS, &plan.changes), "名前,数\n");
        assert_eq!(plan.result, 2);
        assert_eq!(plan.changes.len(), 1);

        let args = parse(json!({"path": "/a.csv", "rows": [
            {"row": 2, "values": ["りんご", "3"]}, {"row": 3, "values": ["みかん", "6"]}]}))
        .unwrap();
        assert!(
            args.plan(&table(FRUITS))
                .err()
                .unwrap()
                .starts_with("VALUE_MISMATCH: 3 行の今の値は「みかん」「5」")
        );
        assert_eq!(
            parse(json!({"path": "/a.csv", "rows": [
                {"row": 2, "values": []}, {"row": 2, "values": []}]}))
            .unwrap_err(),
            "INVALID_ARGUMENT: rows で同じ行（2）を 2 回指しています。1 つの行は 1 回だけ指定してください。"
        );
    }

    #[test]
    fn insert_columns_checks_the_first_row_value() {
        let parse = |value| InsertColumnsArgs::parse(&object(value)).unwrap();
        let args = parse(json!({"path": "/a.csv", "columns": [["色", "赤"]],
            "after": {"column": 1, "firstRowValue": "名前"}}));
        let plan = args.plan(&table(FRUITS)).unwrap();
        assert_eq!(
            apply(FRUITS, &plan.changes),
            "名前,色,数\nりんご,赤,3\nみかん,,5\n"
        );
        assert_eq!(plan.result, (2, 2));
        let args = parse(json!({"path": "/a.csv", "columns": [["a"], ["b"]], "at": "end"}));
        assert_eq!(args.plan(&table(FRUITS)).unwrap().result, (3, 4));

        let args = parse(json!({"path": "/a.csv", "columns": [["色"]],
            "before": {"column": 2, "firstRowValue": "色"}}));
        assert_eq!(
            args.plan(&table(FRUITS)).err().unwrap(),
            "VALUE_MISMATCH: 2 列の 1 行目の今の値は「数」で、firstRowValue「色」と違います。read_table で読み直してください。"
        );
        // 1 行目にその列のセルがなければ、今の値は空の文字列。
        let args = parse(json!({"path": "/a.csv", "columns": [["色"]],
            "before": {"column": 2, "firstRowValue": ""}}));
        assert!(args.plan(&table("a\nb,c\n")).is_ok());

        let args = parse(json!({"path": "/a.csv", "columns": [["a", "b", "c", "d"]], "at": "end"}));
        assert!(args.plan(&table(FRUITS)).err().unwrap().starts_with(
            "INVALID_ARGUMENT: columns の 1 つ目の列の値の数（4）が今の rowCount（3）より多い"
        ));
        let args = parse(json!({"path": "/a.csv", "columns": [["a"]], "at": "start"}));
        assert!(
            args.plan(&table(""))
                .err()
                .unwrap()
                .starts_with("INVALID_ARGUMENT: 0 行の表には列を入れられません。")
        );
        let args = parse(
            json!({"path": "/a.csv", "columns": [["a"]], "after": {"column": 1, "firstRowValue": ""}}),
        );
        assert!(
            args.plan(&table(""))
                .err()
                .unwrap()
                .starts_with("OUT_OF_RANGE: 列 1 はありません（今の columnCount は 0）")
        );
    }

    #[test]
    fn delete_columns_keep_at_least_one_column() {
        let parse = |value| DeleteColumnsArgs::parse(&object(value));
        let after = "名前,色,数\nりんご,赤,3\nみかん,,5\n";
        let args =
            parse(json!({"path": "/a.csv", "columns": [{"column": 2, "firstRowValue": "色"}]}))
                .unwrap();
        let plan = args.plan(&table(after)).unwrap();
        assert_eq!(apply(after, &plan.changes), FRUITS);
        assert_eq!(plan.result, 1);

        let args = parse(json!({"path": "/a.csv", "columns": [
            {"column": 1, "firstRowValue": "名前"}, {"column": 2, "firstRowValue": "数"}]}))
        .unwrap();
        assert_eq!(
            args.plan(&table(FRUITS)).err().unwrap(),
            "INVALID_ARGUMENT: 列をすべては消せません（今の columnCount は 2）。少なくとも 1 列を残してください。"
        );
        assert!(
            parse(json!({"path": "/a.csv", "columns": [
                {"column": 1, "firstRowValue": ""}, {"column": 1, "firstRowValue": ""}]}))
            .unwrap_err()
            .starts_with("INVALID_ARGUMENT: columns で同じ列（1）を 2 回")
        );
        let many: Vec<Value> = (1..=101)
            .map(|c| json!({"column": c, "firstRowValue": ""}))
            .collect();
        assert!(
            parse(json!({"path": "/a.csv", "columns": many}))
                .unwrap_err()
                .starts_with("INVALID_ARGUMENT: columns は 1〜100 個")
        );
    }
}
