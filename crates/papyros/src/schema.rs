//! Prop schema introspection and JSON Schema (Draft 2020-12) export.

use akku::json::{Number, Object, Value as Json};

use crate::front::{Prop, Ty};

pub const JSON_SCHEMA_DRAFT: &str = "https://json-schema.org/draft/2020-12/schema";

/// Export declared props as a structured JSON array for editors and form builders.
pub fn props_to_json(props: &[Prop]) -> Json {
    Json::Array(props.iter().map(prop_info_json).collect())
}

fn prop_info_json(prop: &Prop) -> Json {
    let mut obj = Object::new();
    obj.insert("name", Json::String(prop.name.clone()));
    obj.insert("type", Json::String(prop.ty.name()));
    obj.insert("required", Json::Bool(prop.required));
    if let Some(raw) = &prop.default {
        match parse_default_json(&prop.ty, raw) {
            Some(v) => {
                obj.insert("default", v);
            }
            None => {
                obj.insert("default", Json::String(raw.clone()));
                obj.insert("defaultExpression", Json::Bool(true));
            }
        }
    }
    if prop.line > 0 {
        obj.insert("line", Json::from(prop.line as i64));
    }
    match &prop.ty {
        Ty::List(inner) => {
            obj.insert("items", ty_info_json(inner));
        }
        Ty::Object(fields) if !fields.is_empty() => {
            obj.insert("fields", props_to_json(fields));
        }
        _ => {}
    }
    Json::Object(obj)
}

fn ty_info_json(ty: &Ty) -> Json {
    let mut obj = Object::new();
    obj.insert("type", Json::String(ty.name()));
    match ty {
        Ty::List(inner) => {
            obj.insert("items", ty_info_json(inner));
        }
        Ty::Object(fields) if !fields.is_empty() => {
            obj.insert("fields", props_to_json(fields));
        }
        _ => {}
    }
    Json::Object(obj)
}

/// Export declared props as a standard JSON Schema (Draft 2020-12) object.
pub fn props_to_json_schema(props: &[Prop], title: Option<&str>, description: Option<&str>) -> Json {
    let mut root = Object::new();
    root.insert("$schema", Json::String(JSON_SCHEMA_DRAFT.into()));
    if let Some(t) = title.filter(|s| !s.is_empty()) {
        root.insert("title", Json::String(t.to_string()));
    }
    if let Some(d) = description.filter(|s| !s.is_empty()) {
        root.insert("description", Json::String(d.to_string()));
    }
    insert_object_schema(&mut root, props);
    Json::Object(root)
}

fn insert_object_schema(obj: &mut Object, fields: &[Prop]) {
    obj.insert("type", Json::String("object".into()));
    let mut properties = Object::new();
    let mut required = Vec::new();
    for prop in fields {
        properties.insert(prop.name.clone(), prop_to_schema(prop));
        if prop.required {
            required.push(Json::String(prop.name.clone()));
        }
    }
    obj.insert("properties", Json::Object(properties));
    if !required.is_empty() {
        obj.insert("required", Json::Array(required));
    }
}

fn prop_to_schema(prop: &Prop) -> Json {
    let mut obj = ty_to_schema_object(&prop.ty);
    if let Some(raw) = &prop.default {
        match parse_default_json(&prop.ty, raw) {
            Some(v) => {
                obj.insert("default", v);
            }
            None => {
                obj.insert("x-papyros-default", Json::String(raw.clone()));
            }
        }
    }
    Json::Object(obj)
}

fn ty_to_schema_object(ty: &Ty) -> Object {
    let mut obj = Object::new();
    match ty {
        Ty::String => {
            obj.insert("type", Json::String("string".into()));
        }
        Ty::Number => {
            obj.insert("type", Json::String("number".into()));
        }
        Ty::Int => {
            obj.insert("type", Json::String("integer".into()));
        }
        Ty::Bool => {
            obj.insert("type", Json::String("boolean".into()));
        }
        Ty::Date => {
            obj.insert("type", Json::String("string".into()));
            obj.insert("format", Json::String("date".into()));
            obj.insert("x-papyros-type", Json::String("date".into()));
        }
        Ty::Length => {
            obj.insert("type", Json::String("string".into()));
            obj.insert("x-papyros-type", Json::String("length".into()));
        }
        Ty::Color => {
            obj.insert("type", Json::String("string".into()));
            obj.insert("x-papyros-type", Json::String("color".into()));
        }
        Ty::Path => {
            obj.insert("type", Json::String("string".into()));
            obj.insert("x-papyros-type", Json::String("image".into()));
        }
        Ty::Content => {
            obj.insert("type", Json::String("string".into()));
            obj.insert("x-papyros-type", Json::String("content".into()));
        }
        Ty::Any => {
            obj.insert("x-papyros-type", Json::String("any".into()));
        }
        Ty::List(inner) => {
            obj.insert("type", Json::String("array".into()));
            obj.insert("items", Json::Object(ty_to_schema_object(inner)));
        }
        Ty::Object(fields) => {
            if fields.is_empty() {
                obj.insert("type", Json::String("object".into()));
            } else {
                insert_object_schema(&mut obj, fields);
            }
        }
    }
    obj
}

/// Convert a literal frontmatter default expression into a JSON value when possible.
fn parse_default_json(ty: &Ty, raw: &str) -> Option<Json> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed {
        "true" | "True" => return Some(Json::Bool(true)),
        "false" | "False" => return Some(Json::Bool(false)),
        "null" | "none" | "None" => return Some(Json::Null),
        _ => {}
    }
    if let Ok(v) = akku::json::parse(trimmed) {
        return Some(v);
    }
    if let Some(s) = trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        return Some(Json::String(s.to_string()));
    }
    match ty {
        Ty::Int => trimmed.parse::<i64>().ok().map(Json::from),
        Ty::Number => trimmed.parse::<f64>().ok().and_then(Number::from_f64).map(Json::Number),
        Ty::Length | Ty::Color | Ty::Date | Ty::Path | Ty::String | Ty::Content => {
            // Bare literal values in frontmatter defaults like `10mm`, `#1a2b3c`, `2026-01-01`.
            if !trimmed.contains('(') && !trimmed.contains('{') && trimmed != "today" {
                Some(Json::String(trimmed.to_string()))
            } else {
                None
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Project;

    #[test]
    fn project_and_prepared_export_props_and_json_schema() {
        let src = r##"---
title: Invoice
description: Monthly customer invoice
props:
  number: string
  date: date
  vat: number = 19
  count: int = 3
  paid: bool = false
  note: string?
  accent: color = "#2563eb"
  margin: length = 20mm
  logo: path?
  customer: { name: string, city: string? }
  items: [{ text: string, qty: number = 1, price: number }]
---
# Invoice {number}
"##;
        let project = Project::from_source(src);
        let props = project.props().expect("props parsed");
        assert_eq!(props.len(), 11);

        let schema = project.props_json_schema().expect("schema built");
        let prepared = project.prepare().expect("prepare succeeds");
        assert_eq!(schema, prepared.props_json_schema(), "Project and Prepared schemas match");
        assert_eq!(project.props_json().unwrap(), prepared.props_json());

        let obj = schema.as_object().expect("root is object");
        assert_eq!(obj.get("$schema").and_then(Json::as_str), Some(JSON_SCHEMA_DRAFT));
        assert_eq!(obj.get("title").and_then(Json::as_str), Some("Invoice"));
        assert_eq!(obj.get("description").and_then(Json::as_str), Some("Monthly customer invoice"));
        assert_eq!(obj.get("type").and_then(Json::as_str), Some("object"));

        let req: Vec<&str> = obj
            .get("required")
            .and_then(Json::as_array)
            .expect("required array")
            .iter()
            .filter_map(Json::as_str)
            .collect();
        assert_eq!(req, vec!["number", "date", "customer", "items"]);

        let properties = obj.get("properties").and_then(Json::as_object).expect("properties");
        assert_eq!(properties["date"].as_object().unwrap()["format"].as_str(), Some("date"));
        assert_eq!(properties["count"].as_object().unwrap()["type"].as_str(), Some("integer"));
        assert_eq!(properties["count"].as_object().unwrap()["default"].as_i64(), Some(3));
        assert_eq!(properties["paid"].as_object().unwrap()["default"].as_bool(), Some(false));
        assert_eq!(properties["margin"].as_object().unwrap()["x-papyros-type"].as_str(), Some("length"));
        assert_eq!(properties["margin"].as_object().unwrap()["default"].as_str(), Some("20mm"));
        assert_eq!(properties["logo"].as_object().unwrap()["x-papyros-type"].as_str(), Some("image"));

        let customer = properties["customer"].as_object().unwrap();
        assert_eq!(customer["type"].as_str(), Some("object"));
        assert_eq!(
            customer["required"].as_array().unwrap().iter().filter_map(Json::as_str).collect::<Vec<_>>(),
            vec!["name"]
        );

        let items = properties["items"].as_object().unwrap();
        assert_eq!(items["type"].as_str(), Some("array"));
        let item_obj = items["items"].as_object().unwrap();
        assert_eq!(item_obj["type"].as_str(), Some("object"));
        assert_eq!(
            item_obj["required"].as_array().unwrap().iter().filter_map(Json::as_str).collect::<Vec<_>>(),
            vec!["text", "price"]
        );
    }

    #[test]
    fn document_without_frontmatter_produces_empty_schema() {
        let project = Project::from_source("# Just Markdown\n");
        assert!(project.props().unwrap().is_empty());
        let schema = project.props_json_schema().unwrap();
        let obj = schema.as_object().unwrap();
        assert_eq!(obj["type"].as_str(), Some("object"));
        assert!(obj["properties"].as_object().unwrap().is_empty());
        assert!(!obj.contains_key("required"));
    }
}
