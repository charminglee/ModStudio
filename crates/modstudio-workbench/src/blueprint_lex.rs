//! 蓝图反编译伪代码与 JSON 行级词法高亮器及搜索匹配统计。

/// 语法着色词法类别（直接映射至 GPUI 主题色板）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    TypeName,
    Function,
    LabelOrOp,
    Property,
    String,
    Number,
    BoolOrNull,
    Comment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LexToken {
    pub kind: TokenKind,
    pub text: String,
}

/// 对蓝图伪代码单行执行词法切片（对齐旧版 `workbench-json-preview.tsx` 规则）。
pub fn lex_blueprint_line(line: &str) -> Vec<LexToken> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut type_next = false;
    let indent = bytes
        .iter()
        .take_while(|&&b| b == b' ' || b == b'\t')
        .count();
    let line_is_class = line.starts_with("class ");

    while i < bytes.len() {
        // 空白段
        if bytes[i].is_ascii_whitespace() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            tokens.push(LexToken {
                kind: TokenKind::Plain,
                text: line[start..i].to_string(),
            });
            continue;
        }

        // 行注释 //
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            tokens.push(LexToken {
                kind: TokenKind::Comment,
                text: line[i..].to_string(),
            });
            break;
        }

        // 字符串 "..." 或 '...'
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            tokens.push(LexToken {
                kind: TokenKind::String,
                text: line[start..i].to_string(),
            });
            continue;
        }

        // 数字字面量（十六进制／十进制／浮点）
        if bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            if bytes[i] == b'-' {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'0' && matches!(bytes[i + 1], b'x' | b'X') {
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                    i += 1;
                }
            } else {
                while i < bytes.len()
                    && (bytes[i].is_ascii_digit() || matches!(bytes[i], b'.' | b'e' | b'E'))
                {
                    i += 1;
                }
            }
            tokens.push(LexToken {
                kind: TokenKind::Number,
                text: line[start..i].to_string(),
            });
            continue;
        }

        // 标识符与关键字
        let ch = line[i..].chars().next().unwrap();
        if ch.is_alphabetic() || ch == '_' {
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let next_ch = line[i..].chars().next().unwrap();
                if next_ch.is_alphanumeric() || next_ch == '_' {
                    i += next_ch.len_utf8();
                } else {
                    break;
                }
            }
            let word = &line[start..i];
            let kind = match word {
                "class" | "struct" | "enum" => {
                    type_next = true;
                    TokenKind::Keyword
                }
                "function" | "return" | "if" | "else" | "goto" | "self" | "public" | "private" => {
                    TokenKind::Keyword
                }
                "true" | "false" | "null" | "nullptr" => TokenKind::BoolOrNull,
                _ if word.starts_with("L_")
                    && word.len() > 2
                    && word[2..].bytes().all(|b| b.is_ascii_hexdigit()) =>
                {
                    TokenKind::LabelOrOp
                }
                _ if word.starts_with("EX_") => TokenKind::LabelOrOp,
                _ => {
                    let was_type_next = type_next;
                    type_next = false;
                    let rest = line[i..].trim_start();
                    if was_type_next || line_is_class {
                        TokenKind::TypeName
                    } else if rest.starts_with('(') {
                        TokenKind::Function
                    } else if start == indent
                        && rest.chars().next().is_some_and(|c| {
                            c == '<' || c == '*' || c.is_alphanumeric() || c == '_'
                        })
                    {
                        TokenKind::TypeName
                    } else {
                        TokenKind::Plain
                    }
                }
            };
            tokens.push(LexToken {
                kind,
                text: word.to_string(),
            });
            continue;
        }

        // 其余单个标点符号
        let end = i + ch.len_utf8();
        tokens.push(LexToken {
            kind: TokenKind::Plain,
            text: line[i..end].to_string(),
        });
        i = end;
    }

    tokens
}

/// 对 JSON 单行执行轻量词法着色。
pub fn lex_json_line(line: &str) -> Vec<LexToken> {
    let mut tokens = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            tokens.push(LexToken {
                kind: TokenKind::Plain,
                text: line[start..i].to_string(),
            });
            continue;
        }

        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let is_prop = line[i..].trim_start().starts_with(':');
            tokens.push(LexToken {
                kind: if is_prop {
                    TokenKind::Property
                } else {
                    TokenKind::String
                },
                text: line[start..i].to_string(),
            });
            continue;
        }

        if bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                i += 1;
            }
            tokens.push(LexToken {
                kind: TokenKind::Number,
                text: line[start..i].to_string(),
            });
            continue;
        }

        if line[i..].starts_with("true") || line[i..].starts_with("null") {
            tokens.push(LexToken {
                kind: TokenKind::BoolOrNull,
                text: line[i..i + 4].to_string(),
            });
            i += 4;
            continue;
        }
        if line[i..].starts_with("false") {
            tokens.push(LexToken {
                kind: TokenKind::BoolOrNull,
                text: line[i..i + 5].to_string(),
            });
            i += 5;
            continue;
        }

        let ch = line[i..].chars().next().unwrap();
        let end = i + ch.len_utf8();
        tokens.push(LexToken {
            kind: TokenKind::Plain,
            text: line[i..end].to_string(),
        });
        i = end;
    }

    tokens
}

/// 在多行文本中查找匹配行号集合（支持区分大小写开关）。
pub fn find_matching_lines(lines: &[String], needle: &str, case_sensitive: bool) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    if case_sensitive {
        lines
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| line.contains(needle).then_some(idx))
            .collect()
    } else {
        let lower = needle.to_ascii_lowercase();
        lines
            .iter()
            .enumerate()
            .filter_map(|(idx, line)| line.to_ascii_lowercase().contains(&lower).then_some(idx))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexes_blueprint_keywords_labels_opcodes_and_comments() {
        let tokens = lex_blueprint_line("  function Tick() // EX_Let L_00A0");
        assert!(
            tokens
                .iter()
                .any(|t| t.kind == TokenKind::Keyword && t.text == "function")
        );
        assert!(
            tokens
                .iter()
                .any(|t| t.kind == TokenKind::Function && t.text == "Tick")
        );
        assert!(tokens.iter().any(|t| t.kind == TokenKind::Comment));

        let op_tokens = lex_blueprint_line("L_00A0: EX_CallMath(123)");
        assert!(
            op_tokens
                .iter()
                .any(|t| t.kind == TokenKind::LabelOrOp && t.text == "L_00A0")
        );
        assert!(
            op_tokens
                .iter()
                .any(|t| t.kind == TokenKind::LabelOrOp && t.text == "EX_CallMath")
        );
        assert!(
            op_tokens
                .iter()
                .any(|t| t.kind == TokenKind::Number && t.text == "123")
        );
    }

    #[test]
    fn lexes_json_properties_strings_and_booleans() {
        let tokens = lex_json_line(r#"  "Name": "Hero", "Active": true"#);
        assert!(
            tokens
                .iter()
                .any(|t| t.kind == TokenKind::Property && t.text == "\"Name\"")
        );
        assert!(
            tokens
                .iter()
                .any(|t| t.kind == TokenKind::String && t.text == "\"Hero\"")
        );
        assert!(
            tokens
                .iter()
                .any(|t| t.kind == TokenKind::BoolOrNull && t.text == "true")
        );
    }
}
