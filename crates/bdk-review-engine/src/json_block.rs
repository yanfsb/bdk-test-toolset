use crate::error::{EngineError, Result};
use jsonschema::JSONSchema;
use serde_json::Value;

/// Extract a JSON value from fenced ```` ```json ... ``` ```` or ```` ``` ... ``` ```` blocks.
///
/// Prefers the last valid JSON fenced block when multiple exist. Falls back to parsing
/// the trimmed input directly as JSON. Returns [`EngineError::MissingJsonBlock`] if no
/// valid JSON can be extracted.
pub fn extract_json_block(raw: &str) -> Result<Value> {
    if let Some(val) = extract_last_fenced_json(raw) {
        return Ok(val);
    }

    let trimmed = raw.trim();
    if !trimmed.is_empty() {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            return Ok(val);
        }
    }

    Err(EngineError::MissingJsonBlock)
}

/// Validate a JSON value against a JSON Schema.
pub fn validate_against_schema(value: &Value, schema: &Value) -> Result<()> {
    let compiled = JSONSchema::compile(schema)
        .map_err(|e| EngineError::SchemaValidation(format!("invalid schema: {e}")))?;

    if let Err(errors) = compiled.validate(value) {
        let details: Vec<String> = errors
            .map(|err| {
                let path = err.instance_path.to_string();
                if path.is_empty() {
                    err.to_string()
                } else {
                    format!("{path}: {err}")
                }
            })
            .collect();
        return Err(EngineError::SchemaValidation(details.join("; ")));
    }

    Ok(())
}

fn extract_last_fenced_json(raw: &str) -> Option<Value> {
    let lines: Vec<&str> = raw.lines().collect();
    let mut last_valid: Option<Value> = None;

    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let open_ticks = count_leading_backticks(trimmed);
        if open_ticks < 3 {
            continue;
        }

        let after_ticks = &trimmed[open_ticks..];

        // Support single-line fenced blocks like ```json {"a": 1} ```.
        if let Some(inline_val) = try_parse_inline_fence(after_ticks, open_ticks) {
            last_valid = Some(inline_val);
            continue;
        }

        let info = after_ticks.trim().to_ascii_lowercase();
        if !info.is_empty() && info != "json" {
            continue;
        }

        // Find the next closing fence line with at least `open_ticks` backticks.
        for (j, close_line) in lines.iter().enumerate().skip(i + 1) {
            if is_closing_fence(close_line, open_ticks) {
                let body = lines[i + 1..j].join("\n");
                let body_trimmed = body.trim();
                if !body_trimmed.is_empty() {
                    if let Ok(val) = serde_json::from_str::<Value>(body_trimmed) {
                        last_valid = Some(val);
                    }
                }
                break;
            }
        }
    }

    last_valid
}

fn count_leading_backticks(s: &str) -> usize {
    s.bytes().take_while(|&b| b == b'`').count()
}

fn is_closing_fence(line: &str, min_ticks: usize) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= min_ticks && trimmed.bytes().all(|b| b == b'`')
}

fn try_parse_inline_fence(after_ticks: &str, open_ticks: usize) -> Option<Value> {
    let trimmed_end = after_ticks.trim_end();
    let trailing_ticks = trimmed_end.bytes().rev().take_while(|&b| b == b'`').count();
    if trailing_ticks < open_ticks {
        return None;
    }

    let inner = trimmed_end[..trimmed_end.len() - trailing_ticks].trim();
    if inner.is_empty() {
        return None;
    }

    let candidate = if let Some(rest) = strip_json_tag(inner) {
        rest.trim()
    } else {
        inner
    };

    if candidate.is_empty() {
        return None;
    }

    serde_json::from_str::<Value>(candidate).ok()
}

fn strip_json_tag(s: &str) -> Option<&str> {
    if s.len() >= 4 && s[..4].eq_ignore_ascii_case("json") {
        let rest = &s[4..];
        if rest.is_empty() || rest.starts_with(char::is_whitespace) {
            return Some(rest);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    #[test]
    fn extracts_json_fenced_block() {
        let raw = "Here is the output:\n```json\n{\"ok\": true, \"count\": 3}\n```\nDone.";
        let val = extract_json_block(raw).expect("should extract json block");
        assert_eq!(val, json!({"ok": true, "count": 3}));
    }

    #[test]
    fn extracts_plain_fenced_block() {
        let raw = "Result:\n```\n[1, 2, 3]\n```";
        let val = extract_json_block(raw).expect("should extract plain fence");
        assert_eq!(val, json!([1, 2, 3]));
    }

    #[test]
    fn prefers_last_valid_json_block() {
        let raw = r#"
First draft:
```json
{"version": 1}
```
Broken block:
```json
{not valid json}
```
Final answer:
```json
{"version": 2}
```
Trailing noise:
```json
still broken
```
"#;
        let val = extract_json_block(raw).expect("should pick last valid block");
        assert_eq!(val, json!({"version": 2}));
    }

    #[test]
    fn falls_back_to_raw_json() {
        let raw = "  \n {\"direct\": 42} \n ";
        let val = extract_json_block(raw).expect("should parse direct json");
        assert_eq!(val, json!({"direct": 42}));
    }

    #[test]
    fn returns_missing_json_block_on_garbage() {
        let err = extract_json_block("just some plain markdown without json").unwrap_err();
        assert!(matches!(err, EngineError::MissingJsonBlock));
    }

    #[test]
    fn ignores_non_json_language_fence() {
        let raw = "```rust\n123\n```";
        let err = extract_json_block(raw).unwrap_err();
        assert!(matches!(err, EngineError::MissingJsonBlock));
    }

    #[test]
    fn validates_against_schema_success_and_failure() {
        let schema = json!({
            "type": "object",
            "required": ["id", "severity"],
            "properties": {
                "id": { "type": "string" },
                "severity": { "enum": ["blocking", "nonblocking", "informative"] }
            }
        });

        let valid = json!({"id": "F1", "severity": "blocking"});
        validate_against_schema(&valid, &schema).expect("valid payload should pass");

        let invalid = json!({"id": 123});
        let err = validate_against_schema(&invalid, &schema).unwrap_err();
        assert!(matches!(err, EngineError::SchemaValidation(_)));
    }

    fn arb_json_value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::Bool),
            (-1_000_000i64..1_000_000i64).prop_map(|n| Value::Number(n.into())),
            "[a-zA-Z0-9 _.,:/-]{0,32}".prop_map(Value::String),
        ];

        leaf.prop_recursive(3, 32, 6, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
                prop::collection::btree_map("[a-z_]{1,12}", inner, 0..5)
                    .prop_map(|m| Value::Object(m.into_iter().collect())),
            ]
        })
    }

    proptest! {
        #[test]
        fn arbitrary_strings_never_panic(s in "\\PC*") {
            let _ = extract_json_block(&s);
        }

        #[test]
        fn valid_json_in_fenced_block_always_extracts(
            val in arb_json_value(),
            prefix in "[^`]{0,80}",
            suffix in "[^`]{0,80}",
        ) {
            let serialized = serde_json::to_string_pretty(&val).expect("serialize");
            let doc = format!("{prefix}\n```json\n{serialized}\n```\n{suffix}");
            let extracted = extract_json_block(&doc).expect("must extract wrapped json");
            prop_assert_eq!(extracted, val);
        }
    }
}
