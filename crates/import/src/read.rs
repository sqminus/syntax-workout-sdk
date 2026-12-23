use crate::error::ImportError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LexCell {
    pub value: String,
    pub quoted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub line: usize,
    pub cells: Vec<LexCell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Table {
    pub bom: bool,
    pub delimiter: u8,
    pub records: Vec<Record>,
}

pub(crate) fn read_table(bytes: &[u8]) -> Result<Table, ImportError> {
    let text = std::str::from_utf8(bytes).map_err(|_| ImportError::NotUtf8)?;
    let (bom, text) = if let Some(rest) = text.strip_prefix('\u{feff}') {
        (true, rest)
    } else {
        (false, text)
    };
    if text.is_empty() {
        return Err(ImportError::Empty);
    }
    let delimiter = detect_delimiter(text);
    let records = parse_records(text, delimiter)?;
    if records.is_empty() {
        return Err(ImportError::Empty);
    }
    let parsed = csv_values(text, delimiter)?;
    if parsed.len() != records.len() {
        return Err(ImportError::Inconsistent {
            message: format!(
                "csv crate read {} records, quote lexer read {}",
                parsed.len(),
                records.len()
            ),
        });
    }
    for (index, (csv_row, lex_row)) in parsed.iter().zip(records.iter()).enumerate() {
        if csv_row.len() != lex_row.cells.len()
            || csv_row
                .iter()
                .zip(lex_row.cells.iter())
                .any(|(csv_cell, lex_cell)| csv_cell != &lex_cell.value)
        {
            return Err(ImportError::Inconsistent {
                message: format!(
                    "csv crate and quote lexer disagree on record {} (line {})",
                    index + 1,
                    lex_row.line
                ),
            });
        }
    }
    Ok(Table {
        bom,
        delimiter,
        records,
    })
}

fn detect_delimiter(text: &str) -> u8 {
    let bytes = text.as_bytes();
    let mut commas = 0usize;
    let mut semis = 0usize;
    let mut in_quotes = false;
    let mut index = 0;
    while index < bytes.len() && bytes[index] != b'\n' && bytes[index] != b'\r' {
        if bytes[index] == b'"' {
            if in_quotes && index + 1 < bytes.len() && bytes[index + 1] == b'"' {
                index += 2;
                continue;
            }
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if bytes[index] == b',' {
                commas += 1;
            } else if bytes[index] == b';' {
                semis += 1;
            }
        }
        index += 1;
    }
    if semis > commas { b';' } else { b',' }
}

fn parse_records(text: &str, delimiter: u8) -> Result<Vec<Record>, ImportError> {
    let bytes = text.as_bytes();
    let mut index = 0;
    let mut line = 1usize;
    let mut records = Vec::new();
    while index < bytes.len() {
        let start_line = line;
        let (cells, next, next_line) = parse_record(text, index, line, delimiter)?;
        records.push(Record {
            line: start_line,
            cells,
        });
        index = next;
        line = next_line;
    }
    Ok(records)
}

fn parse_record(
    text: &str,
    mut index: usize,
    mut line: usize,
    delimiter: u8,
) -> Result<(Vec<LexCell>, usize, usize), ImportError> {
    let bytes = text.as_bytes();
    let mut cells = Vec::new();
    loop {
        let (cell, next, next_line) = parse_field(text, index, line, delimiter)?;
        cells.push(cell);
        index = next;
        line = next_line;
        if index >= bytes.len() {
            return Ok((cells, index, line));
        }
        if bytes[index] == delimiter {
            index += 1;
            continue;
        }
        if bytes[index] == b'\r' {
            index += 1;
            if index < bytes.len() && bytes[index] == b'\n' {
                index += 1;
            }
            return Ok((cells, index, line + 1));
        }
        if bytes[index] == b'\n' {
            index += 1;
            return Ok((cells, index, line + 1));
        }
        return Err(ImportError::Csv {
            line,
            message: format!("unexpected byte {} after a field", bytes[index] as char),
        });
    }
}

fn parse_field(
    text: &str,
    mut index: usize,
    mut line: usize,
    delimiter: u8,
) -> Result<(LexCell, usize, usize), ImportError> {
    let bytes = text.as_bytes();
    if index >= bytes.len() {
        return Ok((
            LexCell {
                value: String::new(),
                quoted: false,
            },
            index,
            line,
        ));
    }
    if bytes[index] == b'"' {
        let start_line = line;
        index += 1;
        let mut value = String::new();
        loop {
            if index >= bytes.len() {
                return Err(ImportError::UnclosedQuote { line: start_line });
            }
            if bytes[index] == b'"' {
                if index + 1 < bytes.len() && bytes[index + 1] == b'"' {
                    value.push('"');
                    index += 2;
                    continue;
                }
                index += 1;
                return Ok((
                    LexCell {
                        value,
                        quoted: true,
                    },
                    index,
                    line,
                ));
            }
            if bytes[index] == b'\r' {
                value.push('\r');
                index += 1;
                if index < bytes.len() && bytes[index] == b'\n' {
                    value.push('\n');
                    index += 1;
                }
                line += 1;
                continue;
            }
            if bytes[index] == b'\n' {
                value.push('\n');
                index += 1;
                line += 1;
                continue;
            }
            let ch = text[index..]
                .chars()
                .next()
                .expect("index is on a char boundary");
            value.push(ch);
            index += ch.len_utf8();
        }
    }
    let start = index;
    while index < bytes.len()
        && bytes[index] != delimiter
        && bytes[index] != b'\n'
        && bytes[index] != b'\r'
    {
        if bytes[index] == b'"' {
            return Err(ImportError::Csv {
                line,
                message: "quote in an unquoted field".into(),
            });
        }
        index += 1;
    }
    Ok((
        LexCell {
            value: text[start..index].to_string(),
            quoted: false,
        },
        index,
        line,
    ))
}

fn csv_values(text: &str, delimiter: u8) -> Result<Vec<Vec<String>>, ImportError> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        match record {
            Ok(record) => rows.push(record.iter().map(str::to_string).collect()),
            Err(err) => {
                let line = err
                    .position()
                    .map(|pos| usize::try_from(pos.line()).unwrap_or(usize::MAX))
                    .unwrap_or(0);
                return Err(ImportError::Csv {
                    line,
                    message: err.to_string(),
                });
            }
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_quoted_empty_from_absent_and_keeps_multiline() {
        let raw = "a,b\r\n2020-01-01,\"Name\",1,\"\",\"\",\r\n\"line\r\nline\",\"x\"\r\n";
        let table = read_table(raw.as_bytes()).unwrap();
        assert_eq!(table.delimiter, b',');
        assert!(!table.bom);
        assert_eq!(table.records[1].cells[3].value, "");
        assert!(table.records[1].cells[3].quoted);
        assert_eq!(table.records[1].cells[4].value, "");
        assert!(table.records[1].cells[4].quoted);
        assert_eq!(table.records[1].cells[5].value, "");
        assert!(!table.records[1].cells[5].quoted);
        assert_eq!(table.records[2].line, 3);
        assert_eq!(table.records[2].cells[0].value, "line\r\nline");
        assert!(table.records[2].cells[0].quoted);
    }

    #[test]
    fn semicolon_wins_when_it_is_more_common_outside_quotes() {
        let raw = "\"A\";\"B, still\";\"C\"\n";
        let table = read_table(raw.as_bytes()).unwrap();
        assert_eq!(table.delimiter, b';');
        assert_eq!(table.records[0].cells.len(), 3);
        assert_eq!(table.records[0].cells[1].value, "B, still");
    }

    #[test]
    fn a_blank_line_is_rejected_when_the_parsers_disagree() {
        // INVARIANT: The csv crate skips a blank line. The quote lexer counts it as a
        // record. Disagreeing parsers are a rejection, not a guess.
        let err = crate::plan(
            b"a,b\n1,2\n\n",
            &crate::ImportOptions::new("UTC"),
            &crate::VaultIndex::default(),
        )
        .unwrap_err();
        match err {
            ImportError::Inconsistent { message } => {
                assert_eq!(message, "csv crate read 2 records, quote lexer read 3");
            }
            other => panic!("{other}"),
        }
    }

    #[test]
    fn strips_bom_and_rejects_unclosed_quotes() {
        let raw = "\u{feff}a,b\n1,2\n";
        let table = read_table(raw.as_bytes()).unwrap();
        assert!(table.bom);
        assert_eq!(table.records[0].cells[0].value, "a");
        let err = read_table(b"\"abc,def\n").unwrap_err();
        assert!(matches!(err, ImportError::UnclosedQuote { line: 1 }));
    }
}
