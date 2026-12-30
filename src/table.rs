//! Tables use a header row and ordered values. CSV cells remain strings so
//! identifiers such as 00123 survive a round trip.
use crate::{
    Settings,
    catalog::detect,
    document::{self, escape, read_utf8},
    pdf,
};
use anyhow::{Context, Result, bail, ensure};
use calamine::{Data, Reader, open_workbook_auto};
use serde_json::{Map, Value, json};
use std::{collections::HashSet, fs, path::Path};

struct Table {
    headers: Vec<String>,
    rows: Vec<Vec<Value>>,
}
fn cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}
fn validate(headers: &[String]) -> Result<()> {
    let mut keys = HashSet::new();
    ensure!(!headers.is_empty(), "No columns");
    for h in headers {
        ensure!(
            !h.trim().is_empty() && keys.insert(h),
            "Column names must be nonempty and unique"
        )
    }
    Ok(())
}
impl Table {
    fn from_rows(data: Vec<Vec<Value>>) -> Result<Self> {
        let mut data = data.into_iter();
        let headers = data
            .next()
            .context("No rows")?
            .iter()
            .map(cell)
            .collect::<Vec<_>>();
        validate(&headers)?;
        let rows = data
            .map(|mut row| {
                ensure!(row.len() <= headers.len(), "Row wider than headers");
                row.resize(headers.len(), Value::Null);
                Ok(row)
            })
            .collect::<Result<_>>()?;
        Ok(Self { headers, rows })
    }
    fn from_value(value: Value) -> Result<Self> {
        let rows = match value {
            Value::Array(a) => a,
            Value::Object(_) => vec![value],
            _ => bail!("A table needs an array of objects or rows"),
        };
        if rows.first().is_some_and(Value::is_array) {
            let data = rows
                .into_iter()
                .map(|r| match r {
                    Value::Array(a) => Ok(a),
                    _ => bail!("Expected an array for each row"),
                })
                .collect::<Result<_>>()?;
            return Self::from_rows(data);
        }
        let mut headers = vec![];
        let mut seen = HashSet::new();
        for row in &rows {
            for key in row
                .as_object()
                .context("Each record must be an object")?
                .keys()
            {
                if seen.insert(key) {
                    headers.push(key.clone())
                }
            }
        }
        validate(&headers)?;
        ensure!(
            rows.len().saturating_mul(headers.len()) <= 5_000_000,
            "Table exceeds five million cells"
        );
        let rows = rows
            .into_iter()
            .map(|mut row| {
                headers
                    .iter()
                    .map(|h| row.get_mut(h).map(Value::take).unwrap_or(Value::Null))
                    .collect()
            })
            .collect();
        Ok(Self { headers, rows })
    }
    fn records(&self) -> Value {
        Value::Array(
            self.rows
                .iter()
                .map(|row| {
                    Value::Object(
                        self.headers
                            .iter()
                            .cloned()
                            .zip(row.iter().cloned())
                            .collect::<Map<_, _>>(),
                    )
                })
                .collect(),
        )
    }
    fn read(path: &Path, from: &str) -> Result<Self> {
        if matches!(from, "csv" | "tsv") {
            let mut reader = csv::ReaderBuilder::new()
                .delimiter(if from == "tsv" { b'\t' } else { b',' })
                .from_path(path)?;
            let headers = reader
                .headers()?
                .iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            validate(&headers)?;
            let rows = reader
                .records()
                .map(|r| r.map(|record| record.into_iter().map(|x| json!(x)).collect()))
                .collect::<std::result::Result<Vec<Vec<Value>>, _>>()?;
            return Ok(Self { headers, rows });
        }
        let mut wb = open_workbook_auto(path)?;
        let range = wb
            .worksheet_range_at(0)
            .context("Workbook has no sheets")??;
        ensure!(
            range.width().saturating_mul(range.height()) <= 5_000_000,
            "Table exceeds five million cells"
        );
        Self::from_rows(
            range
                .rows()
                .map(|row| {
                    row.iter()
                        .map(|x| match x {
                            Data::Empty => Value::Null,
                            Data::Int(n) => json!(n),
                            Data::Float(f) => json!(f),
                            Data::Bool(b) => json!(b),
                            _ => json!(x.to_string()),
                        })
                        .collect()
                })
                .collect(),
        )
    }
    fn xlsx(&self, path: &Path, s: &Settings) -> Result<()> {
        ensure!(
            self.headers.len() <= 16384 && self.rows.len() < 1048576,
            "Too many rows or columns for XLSX"
        );
        let mut zip = document::office_start(path, "spreadsheetml", "xl/workbook.xml")?;
        document::entry(
            &mut zip,
            "xl/workbook.xml",
            &format!(
                r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
                document::REL
            ),
        )?;
        document::entry(
            &mut zip,
            "xl/_rels/workbook.xml.rels",
            &format!(
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
                document::REL
            ),
        )?;
        let mut xml = String::from(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
        );
        let headers = self.headers.iter().map(|h| json!(h)).collect::<Vec<_>>();
        for (i, row) in std::iter::once(&headers)
            .chain(self.rows.iter())
            .enumerate()
        {
            s.active()?;
            s.progress.report(i as u64, self.rows.len() as u64 + 1);
            xml.push_str(&format!("<row r=\"{}\">", i + 1));
            for (col, v) in row.iter().enumerate() {
                let loc = format!("{}{}", column(col + 1), i + 1);
                let value = match v {
                    Value::Number(n) => format!("<c r=\"{loc}\"><v>{n}</v></c>"),
                    Value::Bool(b) => format!("<c r=\"{loc}\" t=\"b\"><v>{}</v></c>", u8::from(*b)),
                    _ => {
                        let contents = cell(v);
                        ensure!(
                            contents.encode_utf16().count() <= 32767,
                            "Cell {loc} exceeds the Excel text limit"
                        );
                        format!(
                            r#"<c r="{loc}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                            escape(&contents)
                        )
                    }
                };
                xml.push_str(&value);
            }
            xml.push_str("</row>")
        }
        xml.push_str("</sheetData></worksheet>");
        document::entry(&mut zip, "xl/worksheets/sheet1.xml", &xml)?;
        zip.finish()?;
        Ok(())
    }
    fn write(self, dst: &Path, to: &str, s: &Settings) -> Result<()> {
        if to == "xlsx" {
            return self.xlsx(dst, s);
        }
        if matches!(to, "csv" | "tsv") {
            let mut w = csv::WriterBuilder::new()
                .delimiter(if to == "csv" { b',' } else { b'\t' })
                .from_path(dst)?;
            w.write_record(&self.headers)?;
            let total = self.rows.len() as u64;
            for (i, r) in self.rows.into_iter().enumerate() {
                s.active()?;
                s.progress.report(i as u64, total);
                w.write_record(r.iter().map(cell))?
            }
            w.flush()?;
            return Ok(());
        }
        let mut body = String::new();
        if to == "html" {
            body.push_str("<table>")
        }
        for (i, row) in std::iter::once(self.headers)
            .chain(self.rows.iter().map(|r| r.iter().map(cell).collect()))
            .enumerate()
        {
            s.active()?;
            s.progress.report(i as u64, self.rows.len() as u64 + 1);
            match to {
                "html" => {
                    let tag = if i == 0 { "th" } else { "td" };
                    body.push_str("<tr>");
                    for s in row {
                        body.push_str(&format!("<{tag}>{}</{tag}>", escape(&s)))
                    }
                    body.push_str("</tr>")
                }
                "md" => {
                    body.push_str("| ");
                    body.push_str(
                        &row.iter()
                            .map(|v| v.replace('|', "\\|").replace('\n', "<br>"))
                            .collect::<Vec<_>>()
                            .join(" | "),
                    );
                    body.push_str(" |\n");
                    if i == 0 {
                        body.push_str(&format!("|{}\n", " --- |".repeat(row.len())))
                    }
                }
                _ => {
                    body.push_str(&row.join("\t"));
                    body.push('\n')
                }
            }
        }
        if to == "html" {
            body.push_str("</table>");
            body = document::html("Data", &body)
        }
        if to == "pdf" {
            return pdf::text(&body, dst);
        }
        fs::write(dst, body)?;
        Ok(())
    }
}
fn column(mut n: usize) -> String {
    let mut s = String::new();
    while n > 0 {
        n -= 1;
        s.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26
    }
    s
}
pub fn convert(src: &Path, dst: &Path, s: &Settings) -> Result<()> {
    let from = detect(src);
    let to = s.target.as_str();
    let encoded = |key: &str| matches!(key, "yaml" | "toml" | "json" | "jsonl");
    let mut table = None;
    let value: Value = if encoded(&from) {
        let text = read_utf8(src)?;
        match from.as_str() {
            "yaml" => serde_yaml::from_str(&text)?,
            "toml" => toml::from_str(&text)?,
            "jsonl" => Value::Array(
                text.lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(serde_json::from_str)
                    .collect::<std::result::Result<_, _>>()?,
            ),
            _ => serde_json::from_str(&text)?,
        }
    } else {
        let t = Table::read(src, &from)?;
        let v = if encoded(to) {
            t.records()
        } else {
            Value::Null
        };
        table = Some(t);
        v
    };
    s.active()?;
    let text = match to {
        "json" => serde_json::to_string_pretty(&value)?,
        "jsonl" => {
            let mut lines = String::new();
            let records = value
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(&value));
            for (i, v) in records.iter().enumerate() {
                s.active()?;
                s.progress.report(i as u64, records.len() as u64);
                lines.push_str(&serde_json::to_string(v)?);
                lines.push('\n')
            }
            lines
        }
        "yaml" => serde_yaml::to_string(&value)?,
        "toml" => toml::to_string_pretty(&if value.is_array() {
            json!({"rows":value})
        } else {
            value
        })?,
        _ => {
            let t = match table {
                Some(table) => table,
                None => Table::from_value(value)?,
            };
            return t.write(dst, to, s);
        }
    };
    fs::write(dst, text)?;
    Ok(())
}
