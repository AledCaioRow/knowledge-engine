use crate::model::definition::{
    Definition, DefinitionKey, FieldDefinition, FieldSchema, FieldType,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum DefinitionError {
    #[error("definition not found: {0}")]
    DefinitionNotFound(DefinitionKey),

    #[error("definition inheritance cycle detected: {0:?}")]
    DefinitionCycle(Vec<DefinitionKey>),

    #[error("definition inheritance depth limit exceeded")]
    DepthLimitExceeded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValidationSeverity {
    Hard,
    Amber,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldValidationIssue {
    pub field: String,
    pub code: String,
    pub message: String,
    pub severity: ValidationSeverity,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    pub hard_errors: Vec<FieldValidationIssue>,
    pub amber_warnings: Vec<FieldValidationIssue>,
}

impl ValidationReport {
    pub fn is_valid(&self) -> bool {
        self.hard_errors.is_empty()
    }

    fn hard(
        &mut self,
        field: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.hard_errors.push(FieldValidationIssue {
            field: field.into(),
            code: code.into(),
            message: message.into(),
            severity: ValidationSeverity::Hard,
        });
    }

    fn amber(
        &mut self,
        field: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) {
        self.amber_warnings.push(FieldValidationIssue {
            field: field.into(),
            code: code.into(),
            message: message.into(),
            severity: ValidationSeverity::Amber,
        });
    }
}

pub fn compute_effective_schema(
    definition_key: &DefinitionKey,
    definitions: &BTreeMap<DefinitionKey, Definition>,
) -> Result<FieldSchema, DefinitionError> {
    let mut chain = Vec::new();
    let mut visiting = BTreeSet::new();
    let mut current = Some(definition_key.clone());

    while let Some(key) = current {
        if chain.len() > 64 {
            return Err(DefinitionError::DepthLimitExceeded);
        }

        if !visiting.insert(key.clone()) {
            chain.push(key);
            return Err(DefinitionError::DefinitionCycle(chain));
        }

        let definition = definitions
            .get(&key)
            .ok_or_else(|| DefinitionError::DefinitionNotFound(key.clone()))?;

        chain.push(key);
        current = definition.parent.clone();
    }

    chain.reverse();

    let mut effective = FieldSchema::default();

    for key in chain {
        let definition = definitions
            .get(&key)
            .ok_or_else(|| DefinitionError::DefinitionNotFound(key.clone()))?;

        for (field_name, field_definition) in &definition.field_schema.fields {
            effective
                .fields
                .insert(field_name.clone(), field_definition.clone());
        }
    }

    Ok(effective)
}

pub fn validate_metadata_against_definition(
    metadata: &Value,
    effective_schema: &FieldSchema,
) -> ValidationReport {
    let mut report = ValidationReport::default();

    let Some(metadata_object) = metadata.as_object() else {
        report.hard("$", "metadata_not_object", "metadata must be a JSON object");
        return report;
    };

    for (field_name, field_definition) in &effective_schema.fields {
        match metadata_object.get(field_name) {
            Some(value) => validate_field_value(field_name, value, field_definition, &mut report),
            None if field_definition.required => report.hard(
                field_name,
                "missing_required",
                format!("{field_name} is required"),
            ),
            None => {}
        }
    }

    for field_name in metadata_object.keys() {
        if !effective_schema.fields.contains_key(field_name) {
            report.amber(
                field_name,
                "unrecognised_field",
                format!("{field_name} is not in the effective schema and should be kept in schema_overlay or reviewed"),
            );
        }
    }

    report
}

fn validate_field_value(
    field_name: &str,
    value: &Value,
    field_definition: &FieldDefinition,
    report: &mut ValidationReport,
) {
    let type_ok = match field_definition.field_type {
        FieldType::String => value.is_string(),
        FieldType::Integer => value.as_i64().is_some() || value.as_u64().is_some(),
        FieldType::Number => value.is_number(),
        FieldType::Boolean => value.is_boolean(),
        FieldType::Date => value.as_str().is_some_and(is_basic_date),
        FieldType::Datetime => value.as_str().is_some_and(is_basic_datetime),
        FieldType::Enum => value.is_string(),
        FieldType::Array => value.is_array(),
        FieldType::Object => value.is_object(),
        FieldType::Json => true,
    };

    if !type_ok {
        report.hard(
            field_name,
            "wrong_type",
            format!(
                "{} must be {:?}, but got {}",
                field_name,
                field_definition.field_type,
                json_type_name(value)
            ),
        );
        return;
    }

    if let Some(enum_values) = &field_definition.enum_values {
        let Some(value_string) = value.as_str() else {
            report.hard(
                field_name,
                "enum_not_string",
                format!("{field_name} must be a string to validate enum_values"),
            );
            return;
        };

        if !enum_values.iter().any(|allowed| allowed == value_string) {
            report.hard(
                field_name,
                "enum_value_not_allowed",
                format!("{field_name} must be one of: {}", enum_values.join(", ")),
            );
        }
    }

    if let Some(number) = value.as_f64() {
        if let Some(minimum) = field_definition.minimum {
            if number < minimum {
                report.hard(
                    field_name,
                    "below_minimum",
                    format!("{field_name} must be at least {minimum}"),
                );
            }
        }

        if let Some(maximum) = field_definition.maximum {
            if number > maximum {
                report.hard(
                    field_name,
                    "above_maximum",
                    format!("{field_name} must be at most {maximum}"),
                );
            }
        }
    }
}

fn json_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn is_basic_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
}

fn is_basic_datetime(value: &str) -> bool {
    value.contains('T') && value.len() >= 16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::definition::{
        Definition, DefinitionKey, FieldDefinition, FieldSchema, FieldType,
    };
    use serde_json::json;

    fn field(field_type: FieldType, required: bool) -> FieldDefinition {
        FieldDefinition {
            field_type,
            required,
            enum_values: None,
            description: None,
            minimum: None,
            maximum: None,
            format: None,
            items: None,
        }
    }

    fn schema(fields: Vec<(&str, FieldDefinition)>) -> FieldSchema {
        FieldSchema {
            fields: fields
                .into_iter()
                .map(|(name, definition)| (name.to_string(), definition))
                .collect(),
        }
    }

    fn definition(
        id: &str,
        version: i64,
        parent: Option<DefinitionKey>,
        field_schema: FieldSchema,
    ) -> Definition {
        Definition {
            key: DefinitionKey::new(id, version),
            name: id.to_string(),
            parent,
            field_schema,
            default_facets: Vec::new(),
            extraction_strategy: None,
        }
    }

    #[test]
    fn compute_effective_schema_merges_root_to_leaf_child_wins() {
        let base_key = DefinitionKey::new("invoice", 1);
        let child_key = DefinitionKey::new("freelance_invoice", 1);

        let mut definitions = BTreeMap::new();
        definitions.insert(
            base_key.clone(),
            definition(
                "invoice",
                1,
                None,
                schema(vec![
                    ("vendor", field(FieldType::String, true)),
                    ("amount", field(FieldType::String, true)),
                ]),
            ),
        );
        definitions.insert(
            child_key.clone(),
            definition(
                "freelance_invoice",
                1,
                Some(base_key),
                schema(vec![
                    ("amount", field(FieldType::Number, true)),
                    ("project", field(FieldType::String, false)),
                ]),
            ),
        );

        let effective = compute_effective_schema(&child_key, &definitions).unwrap();

        assert_eq!(effective.fields.len(), 3);
        assert_eq!(effective.fields["vendor"].field_type, FieldType::String);
        assert_eq!(effective.fields["amount"].field_type, FieldType::Number);
        assert_eq!(effective.fields["project"].field_type, FieldType::String);
    }

    #[test]
    fn compute_effective_schema_rejects_cycles() {
        let a_key = DefinitionKey::new("a", 1);
        let b_key = DefinitionKey::new("b", 1);

        let mut definitions = BTreeMap::new();
        definitions.insert(
            a_key.clone(),
            definition("a", 1, Some(b_key.clone()), FieldSchema::default()),
        );
        definitions.insert(
            b_key.clone(),
            definition("b", 1, Some(a_key.clone()), FieldSchema::default()),
        );

        let error = compute_effective_schema(&a_key, &definitions).unwrap_err();

        assert!(matches!(error, DefinitionError::DefinitionCycle(_)));
    }

    #[test]
    fn validate_metadata_reports_missing_required_and_wrong_type() {
        let effective = schema(vec![
            ("vendor", field(FieldType::String, true)),
            ("amount", field(FieldType::Number, true)),
        ]);

        let report = validate_metadata_against_definition(
            &json!({
                "amount": "twelve pounds"
            }),
            &effective,
        );

        assert!(!report.is_valid());
        assert!(
            report
                .hard_errors
                .iter()
                .any(|issue| issue.code == "missing_required" && issue.field == "vendor")
        );
        assert!(
            report
                .hard_errors
                .iter()
                .any(|issue| issue.code == "wrong_type" && issue.field == "amount")
        );
    }

    #[test]
    fn validate_metadata_reports_enum_mismatch() {
        let mut status = field(FieldType::Enum, false);
        status.enum_values = Some(vec!["unpaid".into(), "paid".into()]);

        let effective = schema(vec![("status", status)]);

        let report = validate_metadata_against_definition(
            &json!({
                "status": "unknown"
            }),
            &effective,
        );

        assert!(!report.is_valid());
        assert!(
            report
                .hard_errors
                .iter()
                .any(|issue| issue.code == "enum_value_not_allowed")
        );
    }

    #[test]
    fn validate_metadata_keeps_unknown_fields_as_amber_warnings() {
        let effective = schema(vec![("title", field(FieldType::String, true))]);

        let report = validate_metadata_against_definition(
            &json!({
                "title": "Hello",
                "one_off_field": "keep me"
            }),
            &effective,
        );

        assert!(report.is_valid());
        assert_eq!(report.amber_warnings.len(), 1);
        assert_eq!(report.amber_warnings[0].field, "one_off_field");
    }
}
