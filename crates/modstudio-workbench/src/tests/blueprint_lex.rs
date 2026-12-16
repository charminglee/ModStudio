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
