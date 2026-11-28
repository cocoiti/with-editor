//! 表の文書（`docs/spec/table.md`）: どの文書が表の文書か、テキストから表をどう読むか、表を変える操作を
//! テキストにどう書くか。
//!
//! 文書の正本は CSV／TSV のテキスト（`Y.Text`）のままで、表は読むたびにテキストから作る見え方にする
//! （`docs/adr/2026-11-28-table-as-text-view.md`）。表を変える操作は表を書き直さず、変わるセルや行の
//! テキストの範囲だけを書き換える変更（[`Change`] の列）を返す。位置は本文（LF の文字列）のバイトのオフセット。
//!
//! 読み方と書き方の例は `tests/fixtures/table/` の JSON に置き、画面の側と同じ例で確かめられるようにする。

use std::path::Path;

/// 表の文書の区切り文字。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delimiter {
    /// `.csv` の `,`。
    Comma,
    /// `.tsv` のタブ。
    Tab,
}

impl Delimiter {
    /// 拡張子（ドットなし。大文字・小文字は区別しない）から決める。表の文書の拡張子でなければ `None`。
    pub fn from_extension(extension: &str) -> Option<Self> {
        if extension.eq_ignore_ascii_case("csv") {
            Some(Self::Comma)
        } else if extension.eq_ignore_ascii_case("tsv") {
            Some(Self::Tab)
        } else {
            None
        }
    }

    /// パスの拡張子から決める。中身からは推測しない。
    pub fn for_path(path: &Path) -> Option<Self> {
        Self::from_extension(path.extension()?.to_str()?)
    }

    /// 区切り文字のバイト。
    pub fn byte(self) -> u8 {
        match self {
            Self::Comma => b',',
            Self::Tab => b'\t',
        }
    }

    /// 区切り文字の文字。
    pub fn as_char(self) -> char {
        char::from(self.byte())
    }
}

/// 1 つのセル。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    /// セルのテキスト（引用符を含む）の始まり（バイト）。
    pub start: usize,
    /// セルのテキストの終わり（バイト。含まない）。区切り文字か行の終わりの `\n` の手前。
    pub end: usize,
    /// セルの値（引用符を外し、`""` を `"` にしたもの）。
    pub value: String,
}

/// 表の 1 つの行。セルは 1 つ以上ある。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// 行のテキストの始まり（バイト）。
    pub start: usize,
    /// 行のテキストの終わり（バイト。含まない）。行の終わりの `\n` の位置か、本文の末尾。
    pub end: usize,
    /// 次の行の始まり（行の終わりの `\n` の後ろ）。最後の行で本文が `\n` で終わらなければ `end` と同じ。
    pub next: usize,
    pub cells: Vec<Cell>,
}

/// テキストから読んだ表。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub delimiter: Delimiter,
    pub rows: Vec<Row>,
    /// いちばんセルの多い行のセルの数。0 行の表は 0。
    pub column_count: usize,
    /// 閉じない引用符の開きの `"` があるテキストの行番号（1 から）。形が正しい表では `None`。
    pub unclosed_quote_line: Option<usize>,
    /// 本文の長さ（バイト）。
    len: usize,
}

/// 本文を `delimiter` で表として読む（`docs/spec/table.md` の「表の読み方」）。閉じない引用符もエラーにしない。
pub fn parse(content: &str, delimiter: Delimiter) -> Table {
    let bytes = content.as_bytes();
    let len = bytes.len();
    let delim = delimiter.byte();
    let mut rows = Vec::new();
    let mut unclosed_quote_line = None;
    let mut pos = 0;
    while pos < len {
        let row_start = pos;
        let mut cells = Vec::new();
        loop {
            let cell_start = pos;
            let mut value = String::new();
            if bytes.get(pos) == Some(&b'"') {
                pos += 1;
                loop {
                    match content[pos..].find('"') {
                        None => {
                            value.push_str(&content[pos..]);
                            pos = len;
                            unclosed_quote_line =
                                Some(1 + content[..cell_start].matches('\n').count());
                            break;
                        }
                        Some(offset) => {
                            let quote = pos + offset;
                            value.push_str(&content[pos..quote]);
                            if bytes.get(quote + 1) == Some(&b'"') {
                                value.push('"');
                                pos = quote + 2;
                            } else {
                                pos = quote + 1;
                                break;
                            }
                        }
                    }
                }
            }
            // 引用符付きでないセル、または閉じの `"` の後ろ（寛容に読む）。
            let stop = content[pos..]
                .bytes()
                .position(|b| b == delim || b == b'\n')
                .map_or(len, |offset| pos + offset);
            value.push_str(&content[pos..stop]);
            pos = stop;
            cells.push(Cell {
                start: cell_start,
                end: pos,
                value,
            });
            if bytes.get(pos) == Some(&delim) {
                pos += 1;
                continue;
            }
            break;
        }
        let row_end = pos;
        if pos < len {
            // 引用符の外の `\n`。
            pos += 1;
        }
        rows.push(Row {
            start: row_start,
            end: row_end,
            next: pos,
            cells,
        });
    }
    let column_count = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
    Table {
        delimiter,
        rows,
        column_count,
        unclosed_quote_line,
        len,
    }
}

impl Table {
    /// 行の数。
    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// 各行のセルの値を `column_count` まで空の値で埋めたもの。
    pub fn values(&self) -> Vec<Vec<String>> {
        (1..=self.rows.len())
            .filter_map(|row| self.row_values(row))
            .collect()
    }

    /// `row` 行目（1 から）のセルの値を `column_count` まで空の値で埋めたもの。行がなければ `None`。
    pub fn row_values(&self, row: usize) -> Option<Vec<String>> {
        let row = self.rows.get(row.checked_sub(1)?)?;
        let mut values: Vec<String> = row.cells.iter().map(|c| c.value.clone()).collect();
        values.resize(self.column_count, String::new());
        Some(values)
    }

    /// `row` 行目（1 から）。
    fn row(&self, row: usize) -> Result<&Row, TableError> {
        row.checked_sub(1)
            .and_then(|index| self.rows.get(index))
            .ok_or(TableError::RowOutOfRange {
                row,
                row_count: self.rows.len(),
            })
    }

    /// `row` 行目・`column` 列目（どちらも 1 から）のセルの値を `value` にする変更。
    /// 列はいくつでもよい（セルが足りない行は区切り文字を足す）。
    pub fn set_cell(
        &self,
        row: usize,
        column: usize,
        value: &str,
    ) -> Result<Vec<Change>, TableError> {
        self.set_cells(&[(row, column, value)])
    }

    /// 各 `(row, column, value)`（番号はどれも操作の前の表で、1 から）のセルの値を `value` にする変更。
    /// 同じセルを 2 回指したときは後のものにする。セルが足りない行は、行の末尾に足りない分の区切り文字を足して書く。
    pub fn set_cells(&self, cells: &[(usize, usize, &str)]) -> Result<Vec<Change>, TableError> {
        // 行ごとに、書く列と値を集める（行・列の順）。
        let mut by_row: std::collections::BTreeMap<usize, std::collections::BTreeMap<usize, &str>> =
            std::collections::BTreeMap::new();
        for &(row, column, value) in cells {
            self.row(row)?;
            if column == 0 {
                return Err(TableError::ColumnOutOfRange {
                    column,
                    max: usize::MAX,
                });
            }
            by_row.entry(row).or_default().insert(column, value);
        }
        let delimiter = self.delimiter.as_char();
        let mut changes = Vec::new();
        for (row, columns) in by_row {
            let target = &self.rows[row - 1];
            let count = target.cells.len();
            for (&column, value) in columns.range(..=count) {
                let cell = &target.cells[column - 1];
                changes.push(Change::new(
                    cell.start,
                    cell.end,
                    encode(value, self.delimiter),
                ));
            }
            // セルの足りない列: 行の末尾に、いちばん右の列までの区切り文字と値をまとめて足す。
            if let Some((&last, _)) = columns.last_key_value()
                && last > count
            {
                let mut insert = String::new();
                for column in count + 1..=last {
                    insert.push(delimiter);
                    if let Some(value) = columns.get(&column) {
                        insert.push_str(&encode(value, self.delimiter));
                    }
                }
                changes.push(Change::new(target.end, target.end, insert));
            }
        }
        Ok(changes)
    }

    /// 新しい行が `row` 行目（1 から、`row_count + 1` までで、`row_count + 1` は最後の行の下）になるように、
    /// セルの値が `values` の行を入れる変更。セルは `column_count` まで空のセルで埋める。
    pub fn insert_row(&self, row: usize, values: &[String]) -> Result<Vec<Change>, TableError> {
        self.insert_rows(row, std::slice::from_ref(&values.to_vec()))
    }

    /// 入れた行の最初が `row` 行目（1 から、`row_count + 1` まで）になるように、`rows` を上から順に入れる変更。
    /// 各行は `column_count` まで（0 行の表では、入れる行のうち最も長い行のセルの数まで）空のセルで埋める。
    /// セルのない行は、空のセル 1 つの行にする。
    pub fn insert_rows(&self, row: usize, rows: &[Vec<String>]) -> Result<Vec<Change>, TableError> {
        let count = self.rows.len();
        if row == 0 || row > count + 1 {
            return Err(TableError::RowOutOfRange {
                row,
                row_count: count,
            });
        }
        let width = rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(self.column_count);
        let delimiter = self.delimiter.as_char().to_string();
        let mut text = String::new();
        for values in rows {
            let mut cells: Vec<String> = values
                .iter()
                .map(|value| encode(value, self.delimiter))
                .collect();
            cells.resize(width.max(1), String::new());
            text.push_str(&cells.join(&delimiter));
            text.push('\n');
        }
        if row <= count {
            let at = self.rows[row - 1].start;
            return Ok(vec![Change::new(at, at, text)]);
        }
        // 本文の末尾に入れる。最後の行が `\n` で終わらなければ、前に `\n` を足す。
        if self.rows.last().is_some_and(|last| last.next == last.end) {
            text.insert(0, '\n');
        }
        Ok(vec![Change::new(self.len, self.len, text)])
    }

    /// `row` 行目（1 から）を消す変更。
    pub fn delete_row(&self, row: usize) -> Result<Vec<Change>, TableError> {
        self.delete_rows(&[row])
    }

    /// `rows`（番号はどれも操作の前の表で、1 から）の行をすべて消す変更。同じ行を 2 回指してもよい。
    /// 隣り合う行の変更は 1 つにまとめる。
    pub fn delete_rows(&self, rows: &[usize]) -> Result<Vec<Change>, TableError> {
        let mut sorted = Vec::with_capacity(rows.len());
        for &row in rows {
            self.row(row)?;
            sorted.push(row);
        }
        sorted.sort_unstable();
        sorted.dedup();
        let mut changes: Vec<Change> = Vec::new();
        for row in sorted {
            let target = &self.rows[row - 1];
            match changes.last_mut() {
                Some(last) if last.end == target.start => last.end = target.next,
                _ => changes.push(Change::new(target.start, target.next, "")),
            }
        }
        // 最後の行で本文が `\n` で終わらない: 消す範囲の前の（残る）行の終わりの `\n` も消す。
        if let Some(last) = changes.last_mut()
            && last.end == self.len
            && last.start > 0
            && self.rows.last().is_some_and(|row| row.next == row.end)
        {
            last.start -= 1;
        }
        Ok(changes)
    }

    /// 新しい列が `column` 列目（1 から、`column_count + 1` まで）になるように列を入れる変更。
    /// `values` は行ごとの値（足りない行は空の値）。
    pub fn insert_column(
        &self,
        column: usize,
        values: &[String],
    ) -> Result<Vec<Change>, TableError> {
        self.insert_columns(column, std::slice::from_ref(&values.to_vec()))
    }

    /// 入れた列の最初が `column` 列目（1 から、`column_count + 1` まで）になるように、`columns` を左から順に入れる変更。
    /// 各列は行ごとの値（上から。足りない行は空の値）。
    pub fn insert_columns(
        &self,
        column: usize,
        columns: &[Vec<String>],
    ) -> Result<Vec<Change>, TableError> {
        let max = self.column_count + 1;
        if column == 0 || column > max {
            return Err(TableError::ColumnOutOfRange { column, max });
        }
        let delimiter = self.delimiter.as_char();
        let mut changes = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            let texts: Vec<String> = columns
                .iter()
                .map(|values| encode(values.get(index).map_or("", String::as_str), self.delimiter))
                .collect();
            let cells = row.cells.len();
            if cells >= column {
                let at = row.cells[column - 1].start;
                let insert: String = texts.iter().map(|t| format!("{t}{delimiter}")).collect();
                changes.push(Change::new(at, at, insert));
                continue;
            }
            // 行の末尾に足す。セルがちょうど column - 1 個の行は空の値も書き、それより少ない行は
            // 空でない値のいちばん右までを書く（すべて空なら触らない）。
            let written = if cells == column - 1 {
                texts.len()
            } else {
                texts
                    .iter()
                    .rposition(|t| !t.is_empty())
                    .map_or(0, |i| i + 1)
            };
            if written == 0 {
                continue;
            }
            let mut insert = delimiter.to_string().repeat(column - 1 - cells);
            for text in &texts[..written] {
                insert.push(delimiter);
                insert.push_str(text);
            }
            changes.push(Change::new(row.end, row.end, insert));
        }
        Ok(changes)
    }

    /// `column` 列目（1 から）を消す変更。`column_count` が 1 の表の列は消せない。
    pub fn delete_column(&self, column: usize) -> Result<Vec<Change>, TableError> {
        self.delete_columns(&[column])
    }

    /// `columns`（番号はどれも操作の前の表で、1 から）の列をすべて消す変更。同じ列を 2 回指してもよい。
    /// 列がすべて消えるとき（`column_count` が 1 の表を含む）は消せない。
    pub fn delete_columns(&self, columns: &[usize]) -> Result<Vec<Change>, TableError> {
        let mut sorted = Vec::with_capacity(columns.len());
        for &column in columns {
            if column == 0 || column > self.column_count {
                return Err(TableError::ColumnOutOfRange {
                    column,
                    max: self.column_count,
                });
            }
            sorted.push(column);
        }
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.len() >= self.column_count {
            return Err(TableError::SingleColumn);
        }
        let mut changes: Vec<Change> = Vec::new();
        for row in &self.rows {
            let cells = &row.cells;
            let deleted: Vec<usize> = sorted
                .iter()
                .copied()
                .filter(|&column| column <= cells.len())
                .collect();
            // 1 列目から続けて消す列（の数）は、そのセルのテキストと後ろの区切り文字を消す
            // （行のセルがすべて消えるときは、セルのテキストだけ）。
            let prefix = deleted
                .iter()
                .zip(1..)
                .take_while(|(column, expected)| **column == *expected)
                .count();
            let mut push = |change: Change| match changes.last_mut() {
                Some(last) if last.end == change.start => last.end = change.end,
                _ => changes.push(change),
            };
            if prefix > 0 {
                let end = cells
                    .get(prefix)
                    .map_or(cells[prefix - 1].end, |next| next.start);
                push(Change::new(cells[0].start, end, ""));
            }
            // ほかの列は、そのセルのテキストとその前の区切り文字を消す。
            for &column in &deleted[prefix..] {
                push(Change::new(
                    cells[column - 2].end,
                    cells[column - 1].end,
                    "",
                ));
            }
        }
        Ok(changes)
    }
}

/// セルの値のテキスト（`docs/spec/table.md` の「セルの値の書き方」）。値の中の `\r\n` は `\n` にしてから書く。
/// 区切り文字・`"`・`\n`・`\r` のどれかを含むときは `"` で囲み、中の `"` を `""` にする。
pub fn encode(value: &str, delimiter: Delimiter) -> String {
    let value = value.replace("\r\n", "\n");
    if value
        .bytes()
        .any(|b| b == delimiter.byte() || matches!(b, b'"' | b'\n' | b'\r'))
    {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// 本文の `start..end` を `insert` に置き換える変更。1 回の操作の変更は重ならず、位置の順に並ぶ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub start: usize,
    pub end: usize,
    pub insert: String,
}

impl Change {
    fn new(start: usize, end: usize, insert: impl Into<String>) -> Self {
        Self {
            start,
            end,
            insert: insert.into(),
        }
    }
}

/// `changes`（[`Table`] の操作が返したもの）を `content` に当てた後の本文。
pub fn apply(content: &str, changes: &[Change]) -> String {
    let mut edited = content.to_owned();
    for change in changes.iter().rev() {
        edited.replace_range(change.start..change.end, &change.insert);
    }
    edited
}

/// 表の操作ができない理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// 行の番号が範囲の外。
    RowOutOfRange { row: usize, row_count: usize },
    /// 列の番号が範囲の外（`max` まで指せる）。
    ColumnOutOfRange { column: usize, max: usize },
    /// 列がすべて消える（`columnCount` が 1 の表の列は消せない）。
    SingleColumn,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn row_values_pads_one_row_to_column_count() {
        let table = parse("a,b,c\nd\n", Delimiter::Comma);
        assert_eq!(
            table.row_values(2),
            Some(vec!["d".to_string(), String::new(), String::new()])
        );
        assert_eq!(table.row_values(1), Some(table.values()[0].clone()));
        assert_eq!(table.row_values(0), None);
        assert_eq!(table.row_values(3), None);
    }

    fn delimiter(case: &Value) -> Delimiter {
        match case["delimiter"].as_str() {
            Some(",") => Delimiter::Comma,
            Some("\t") => Delimiter::Tab,
            other => panic!("区切り文字: {other:?}"),
        }
    }

    fn strings(value: &Value) -> Vec<String> {
        value
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .map(|v| v.as_str().expect("文字列").to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn usize_of(value: &Value) -> usize {
        usize::try_from(value.as_u64().expect("番号")).unwrap()
    }

    fn cases(json: &str) -> Vec<Value> {
        serde_json::from_str::<Value>(json)
            .expect("例の JSON")
            .as_array()
            .expect("例の配列")
            .clone()
    }

    #[test]
    fn 読み方の例() {
        let cases = cases(include_str!("../tests/fixtures/table/read.json"));
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let table = parse(case["content"].as_str().unwrap(), delimiter(&case));
            let rows: Vec<Vec<String>> = case["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(strings)
                .collect();

            assert_eq!(table.values(), rows, "{name}");
            assert_eq!(table.row_count(), rows.len(), "{name}");
            assert_eq!(table.column_count, usize_of(&case["columnCount"]), "{name}");
            assert_eq!(
                table.unclosed_quote_line,
                case["unclosedQuoteLine"].as_u64().map(|n| n as usize),
                "{name}"
            );
        }
    }

    #[test]
    fn 書き方の例() {
        let cases = cases(include_str!("../tests/fixtures/table/write.json"));
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let content = case["content"].as_str().unwrap();
            let table = parse(content, delimiter(&case));
            let op = &case["op"];
            let changes = match op["type"].as_str().unwrap() {
                "setCell" => table.set_cell(
                    usize_of(&op["row"]),
                    usize_of(&op["column"]),
                    op["value"].as_str().unwrap(),
                ),
                "insertRow" => table.insert_row(usize_of(&op["row"]), &strings(&op["values"])),
                "deleteRow" => table.delete_row(usize_of(&op["row"])),
                "insertColumn" => {
                    table.insert_column(usize_of(&op["column"]), &strings(&op["values"]))
                }
                "deleteColumn" => table.delete_column(usize_of(&op["column"])),
                other => panic!("{name}: 操作 {other}"),
            };
            match (&case["expected"], changes) {
                (Value::String(expected), Ok(changes)) => {
                    assert_eq!(&apply(content, &changes), expected, "{name}");
                }
                (Value::Null, Err(_)) => {}
                (expected, got) => panic!("{name}: {expected:?} を期待したが {got:?}"),
            }
        }
    }

    #[test]
    fn 値の書き方() {
        let comma = Delimiter::Comma;
        assert_eq!(encode("abc", comma), "abc");
        assert_eq!(encode("a,b", comma), "\"a,b\"");
        assert_eq!(encode("a\tb", comma), "a\tb");
        assert_eq!(encode("a\tb", Delimiter::Tab), "\"a\tb\"");
        assert_eq!(encode("d\"e", comma), "\"d\"\"e\"");
        assert_eq!(encode("a\r\nb", comma), "\"a\nb\"");
        assert_eq!(encode("a\rb", comma), "\"a\rb\"");
        assert_eq!(encode(" a ", comma), " a ");
        assert_eq!(encode("", comma), "");
    }

    #[test]
    fn 区切り文字は拡張子だけで決める() {
        assert_eq!(
            Delimiter::for_path(Path::new("/d/a.csv")),
            Some(Delimiter::Comma)
        );
        assert_eq!(
            Delimiter::for_path(Path::new("/d/A.CSV")),
            Some(Delimiter::Comma)
        );
        assert_eq!(
            Delimiter::for_path(Path::new("/d/b.Tsv")),
            Some(Delimiter::Tab)
        );
        for path in ["/d/a.md", "/d/a.txt", "/d/csv", "/d/.csv", "/d/a.csv.md"] {
            assert_eq!(Delimiter::for_path(Path::new(path)), None, "{path}");
        }
    }

    #[test]
    fn セルのテキストの範囲は引用符を含む() {
        let content = "a,\"b,c\"\n";
        let table = parse(content, Delimiter::Comma);
        let cells = &table.rows[0].cells;
        assert_eq!(&content[cells[0].start..cells[0].end], "a");
        assert_eq!(&content[cells[1].start..cells[1].end], "\"b,c\"");
        assert_eq!(table.rows[0].end, 7);
        assert_eq!(table.rows[0].next, 8);
    }

    fn applied(
        content: &str,
        op: impl FnOnce(&Table) -> Result<Vec<Change>, TableError>,
    ) -> String {
        let changes = op(&parse(content, Delimiter::Comma)).unwrap();
        // 1 回の操作の変更は重ならず、位置の順に並ぶ。
        for pair in changes.windows(2) {
            assert!(pair[0].end <= pair[1].start, "{changes:?}");
        }
        apply(content, &changes)
    }

    fn owned(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|v| (*v).to_owned()).collect())
            .collect()
    }

    #[test]
    fn 複数のセルは操作の前の表の位置で書く() {
        let content = "名前,数\nりんご,3\nみかん,5\n";
        assert_eq!(
            applied(content, |t| t.set_cells(&[
                (3, 2, "6"),
                (2, 2, "4"),
                (2, 1, "a,\"b\"")
            ])),
            "名前,数\n\"a,\"\"b\"\"\",4\nみかん,6\n"
        );
        // セルの足りない行の足りない列を 2 つ書く。
        assert_eq!(
            applied("a,b,c\nx\n", |t| t.set_cells(&[(2, 3, "z"), (2, 2, "y")])),
            "a,b,c\nx,y,z\n"
        );
        assert_eq!(
            applied("a,b,c,d\nx\n", |t| t.set_cells(&[(2, 4, "w")])),
            "a,b,c,d\nx,,,w\n"
        );
    }

    #[test]
    fn 複数の行を入れる() {
        let content = "名前,数\nりんご,3\n";
        assert_eq!(
            applied(content, |t| t
                .insert_rows(2, &owned(&[&["ぶどう", "7"], &[]]))),
            "名前,数\nぶどう,7\n,\nりんご,3\n"
        );
        assert_eq!(
            applied("a,b", |t| t.insert_rows(2, &owned(&[&["c"], &["d", "e"]]))),
            "a,b\nc,\nd,e\n"
        );
        // 0 行の表は、入れる行のうち最も長い行のセルの数まで埋める。
        assert_eq!(
            applied("", |t| t
                .insert_rows(1, &owned(&[&["a"], &["b", "c", "d"], &[]]))),
            "a,,\nb,c,d\n,,\n"
        );
        assert_eq!(applied("", |t| t.insert_rows(1, &owned(&[&[]]))), "\n");
    }

    #[test]
    fn 複数の行を消す() {
        let content = "h\na\nb\nc\nd\n";
        assert_eq!(applied(content, |t| t.delete_rows(&[2, 3])), "h\nc\nd\n");
        let changes = parse(content, Delimiter::Comma)
            .delete_rows(&[3, 2])
            .unwrap();
        assert_eq!(changes.len(), 1, "隣り合う行は 1 つの変更");
        assert_eq!(applied(content, |t| t.delete_rows(&[2, 4])), "h\nb\nd\n");
        // 最後の行で本文が `\n` で終わらない。
        assert_eq!(applied("h\na\nb", |t| t.delete_rows(&[2, 3])), "h");
        assert_eq!(applied("h\na\nb", |t| t.delete_rows(&[1, 3])), "a");
        assert_eq!(applied("h\na\nb", |t| t.delete_rows(&[1, 2, 3])), "");
    }

    #[test]
    fn 複数の列を入れる() {
        let content = "名前,数\nりんご,3\nみかん,5\n";
        assert_eq!(
            applied(content, |t| t
                .insert_columns(2, &owned(&[&["色", "赤"], &["産地"]]))),
            "名前,色,産地,数\nりんご,赤,,3\nみかん,,,5\n"
        );
        assert_eq!(
            applied(content, |t| t
                .insert_columns(3, &owned(&[&["色"], &["産地"]]))),
            "名前,数,色,産地\nりんご,3,,\nみかん,5,,\n"
        );
        // セルが k−1 個より少ない行は、空でない値のいちばん右までを書く。
        assert_eq!(
            applied("a,b\nx\ny\n", |t| t
                .insert_columns(3, &owned(&[&["c", "", "1"], &["d", "2"]]))),
            "a,b,c,d\nx,,,2\ny,,1\n"
        );
    }

    #[test]
    fn 複数の列を消す() {
        let content = "a,b,c,d\n1,2,3,4\nx\n";
        assert_eq!(
            applied(content, |t| t.delete_columns(&[1, 2])),
            "c,d\n3,4\n\n"
        );
        assert_eq!(
            applied(content, |t| t.delete_columns(&[2, 3])),
            "a,d\n1,4\nx\n"
        );
        assert_eq!(
            applied(content, |t| t.delete_columns(&[4, 1])),
            "b,c\n2,3\n\n"
        );
        assert_eq!(
            applied(content, |t| t.delete_columns(&[2, 4])),
            "a,c\n1,3\nx\n"
        );
        assert_eq!(
            parse(content, Delimiter::Comma).delete_columns(&[1, 2, 3, 4]),
            Err(TableError::SingleColumn)
        );
    }

    #[test]
    fn 範囲の外の操作はエラー() {
        let table = parse("a,b\n", Delimiter::Comma);
        assert_eq!(
            table.set_cell(2, 1, "x"),
            Err(TableError::RowOutOfRange {
                row: 2,
                row_count: 1
            })
        );
        assert!(table.set_cell(0, 1, "x").is_err());
        assert!(table.set_cell(1, 0, "x").is_err());
        assert!(table.insert_row(3, &[]).is_err());
        assert!(table.delete_row(0).is_err());
        assert!(table.insert_column(4, &[]).is_err());
        assert!(table.delete_column(3).is_err());
        assert_eq!(
            parse("a\n", Delimiter::Comma).delete_column(1),
            Err(TableError::SingleColumn)
        );
    }
}
