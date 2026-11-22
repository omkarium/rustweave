// SPDX-License-Identifier: MIT OR Apache-2.0
//! Expression evaluator and runtime operators.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{contains_placeholder, BinOp, Expr, InterpSegment, MatchPattern, Param, UnOp};
use crate::error::DwError;
use crate::number::Number;
use crate::runtime::{Closure, Env, RValue};
use crate::stdlib;
use crate::types::{TypeField, TypeValue};
use crate::value::Value;

/// Evaluates an expression in an environment.
pub fn eval(expr: &Expr, env: &Env) -> Result<RValue, DwError> {
    match expr {
        Expr::Null => Ok(RValue::Val(Value::Null)),
        Expr::Bool(value) => Ok(RValue::Val(Value::Bool(*value))),
        Expr::Number(number) => Ok(RValue::Val(Value::Number(number.clone()))),
        Expr::String(text) => Ok(RValue::Val(Value::String(text.clone()))),
        Expr::Literal(text) => crate::temporal::parse_literal(text)
            .map(RValue::Val)
            .ok_or_else(|| DwError::new(format!("invalid literal '|{text}|'"))),
        Expr::Regex(pattern) => Ok(RValue::Regex(pattern.clone())),
        Expr::Interp(parts) => {
            let mut text = String::new();
            for part in parts {
                match part {
                    InterpSegment::Text(segment) => text.push_str(segment),
                    InterpSegment::Expr(expr) => {
                        let value = as_value(eval(expr, env)?)?;
                        text.push_str(&value.key_string());
                    }
                }
            }
            Ok(RValue::Val(Value::String(text)))
        }
        Expr::Var(name) => {
            if let Some(value) = env.lookup(name) {
                return Ok(value);
            }
            if let Some(value) = stdlib::constant(name) {
                return Ok(RValue::Val(value));
            }
            if let Some(value) = crate::types::builtin(name) {
                return Ok(RValue::Val(Value::Type(Box::new(value))));
            }
            if let Some(builtin) = stdlib::builtin_name(name) {
                return Ok(RValue::Builtin(builtin));
            }
            Err(DwError::new(format!("unresolved name '{name}'")))
        }
        Expr::Array(items) => {
            let mut values = Vec::with_capacity(items.len());
            let mut has_function = false;
            for item in items {
                let evaluated = eval(item, env)?;
                match &evaluated {
                    RValue::Val(_) => {}
                    RValue::Regex(_) => {
                        return Err(DwError::new("expected a value, found a regular expression"))
                    }
                    _ => has_function = true,
                }
                values.push(evaluated);
            }
            if has_function {
                Ok(RValue::FunctionList(values))
            } else {
                Ok(RValue::Val(Value::Array(
                    values
                        .into_iter()
                        .map(|value| match value {
                            RValue::Val(value) => value,
                            _ => unreachable!(),
                        })
                        .collect(),
                )))
            }
        }
        Expr::ArrayCons(head, tail) => {
            let head = as_value(eval(head, env)?)?;
            let tail = as_value(eval(tail, env)?)?;
            match tail {
                Value::Array(mut items) => {
                    items.insert(0, head);
                    Ok(RValue::Val(Value::Array(items)))
                }
                other => Err(DwError::new(format!(
                    "array cons requires an array, found {}",
                    other.type_name()
                ))),
            }
        }
        Expr::Object(entries) => {
            let mut values: Vec<(String, Value)> = Vec::new();
            for (key_expr, value_expr, attributes) in entries {
                let key = as_value(eval(key_expr, env)?)?.key_string();
                let value = as_value(eval(value_expr, env)?)?;
                let value = match attributes {
                    Some(attributes) => {
                        let attributes = as_value(eval(attributes, env)?)?;
                        attach_xml_attributes(value, attributes)?
                    }
                    None => value,
                };
                values.push((key, value));
            }
            Ok(RValue::Val(Value::Object(values)))
        }
        Expr::Unary(op, inner) => {
            let value = as_value(eval(inner, env)?)?;
            match op {
                UnOp::Negate => match value {
                    Value::Number(number) => Ok(RValue::Val(Value::Number(number.neg()))),
                    other => Err(DwError::new(format!("cannot negate {}", other.type_name()))),
                },
                UnOp::Not => match value {
                    Value::Bool(value) => Ok(RValue::Val(Value::Bool(!value))),
                    other => Err(DwError::new(format!(
                        "cannot apply 'not' to {}",
                        other.type_name()
                    ))),
                },
            }
        }
        Expr::Binary(op, left, right) => eval_binary(*op, left, right, env),
        Expr::If(condition, then_branch, else_branch) => {
            let condition = as_value(eval(condition, env)?)?;
            if condition.truthy() {
                eval(then_branch, env)
            } else {
                eval(else_branch, env)
            }
        }
        Expr::Lambda(params, body) => Ok(RValue::Func(Rc::new(Closure {
            params: params.clone(),
            type_params: Vec::new(),
            body: (**body).clone(),
            env: env.clone(),
        }))),
        Expr::Select(target, field) => {
            let target = as_value(eval(target, env)?)?;
            select_field(&target, field).map(RValue::Val)
        }
        Expr::SafeSelect(target, field) => {
            let target = as_value(eval(target, env)?)?;
            let exists = match &target {
                Value::Object(_) => target.get(field).is_some(),
                _ => false,
            };
            Ok(RValue::Val(Value::Bool(exists)))
        }
        Expr::MultiSelect(target, field) => {
            let target = as_value(eval(target, env)?)?;
            Ok(RValue::Val(multi_select(&target, field)))
        }
        Expr::DescendantSelect(target, field) => {
            let target = as_value(eval(target, env)?)?;
            descendant_select(&target, field).map(RValue::Val)
        }
        Expr::DescendantMulti(target, field) => {
            let target = as_value(eval(target, env)?)?;
            Ok(RValue::Val(descendant_multi(&target, field)))
        }
        Expr::KeyValueSelect(target, field) => {
            let target = as_value(eval(target, env)?)?;
            Ok(RValue::Val(key_value_select(&target, field)))
        }
        Expr::AttrSelect(target, key) => {
            let target = as_value(eval(target, env)?)?;
            Ok(RValue::Val(attribute_select(&target, key.as_deref())))
        }
        Expr::SafeAttr(target, key) => {
            let target = as_value(eval(target, env)?)?;
            Ok(RValue::Val(Value::Bool(attribute_exists(
                &target,
                key.as_deref(),
            ))))
        }
        Expr::Index(target, index) => {
            let target = as_value(eval(target, env)?)?;
            let index = as_value(eval(index, env)?)?;
            eval_index(&target, &index).map(RValue::Val)
        }
        Expr::SafeIndex(target, index) => {
            let target = as_value(eval(target, env)?)?;
            let index = as_value(eval(index, env)?)?;
            Ok(RValue::Val(Value::Bool(index_exists(&target, &index))))
        }
        Expr::Filter(target, predicate) => {
            let target = as_value(eval(target, env)?)?;
            filter_select(&target, predicate, env).map(RValue::Val)
        }
        Expr::Assert(inner) => eval_assert(inner, env).map(RValue::Val),
        Expr::Call(callee, args) => eval_call(callee, args, env),
        Expr::Infix(name, left, right) => {
            let call = Expr::Call(
                Box::new(Expr::Var(name.clone())),
                vec![(**left).clone(), (**right).clone()],
            );
            eval(&call, env)
        }
        Expr::As(inner, type_name, options) => {
            let value = as_value(eval(inner, env)?)?;
            let options = match options {
                Some(options) => Some(as_value(eval(options, env)?)?),
                None => None,
            };
            let (cast_options, metadata) = match options {
                Some(Value::Object(entries))
                    if is_cast_options(&entries, &value, &base_type_name(type_name)) =>
                {
                    (Some(Value::Object(entries)), None)
                }
                Some(Value::Object(entries)) => (None, Some(entries)),
                other => (other, None),
            };
            let type_value = type_reference(type_name, env)?;
            let value = cast_to_type(value, &type_value, cast_options.as_ref(), env)?;
            Ok(RValue::Val(match metadata {
                Some(entries) => value.with_metadata(entries),
                None => value,
            }))
        }
        Expr::Is(inner, type_name) => {
            let value = as_value(eval(inner, env)?)?;
            let type_value = type_reference(type_name, env)?;
            let matches = is_type_value(&value, &type_value, env)?;
            Ok(RValue::Val(Value::Bool(matches)))
        }
        Expr::Default(left, right) => {
            let value = as_value(eval(left, env)?)?;
            if value.is_null() {
                eval(right, env)
            } else {
                Ok(RValue::Val(value))
            }
        }
        Expr::Match(subject, arms) => eval_match(subject, arms, env),
        Expr::Do(declarations, body) => {
            let mut local = env.clone();
            let mut declared_types = std::collections::HashSet::new();
            for (name, value) in declarations {
                if matches!(value, Expr::TypeDecl(..)) && !declared_types.insert(name.clone()) {
                    return Err(DwError::new(format!("duplicate type '{name}'")));
                }
                let value = eval(value, &local)?;
                local = local.extend(name.clone(), value);
            }
            eval(body, &local)
        }
        Expr::Using(declarations, body) => {
            let mut local = env.clone();
            for (name, value) in declarations {
                let value = eval(value, &local)?;
                local = local.extend(name.clone(), value);
            }
            eval(body, &local)
        }
        Expr::ObjectSpread(key, value, tail) => {
            let key = as_value(eval(key, env)?)?.key_string();
            let value = as_value(eval(value, env)?)?;
            let tail = as_value(eval(tail, env)?)?;
            match tail {
                Value::Object(entries) => {
                    let mut values = Vec::with_capacity(entries.len() + 1);
                    values.push((key, value));
                    values.extend(entries);
                    Ok(RValue::Val(Value::Object(values)))
                }
                other => Err(DwError::new(format!(
                    "object spread requires an object, found {}",
                    other.type_name()
                ))),
            }
        }
        Expr::MetaKey(target, key) => {
            let target = as_value(eval(target, env)?)?;
            Ok(RValue::Val(
                target
                    .metadata()
                    .and_then(|entries| {
                        entries
                            .iter()
                            .rev()
                            .find(|(name, _)| name == key)
                            .map(|(_, value)| value.clone())
                    })
                    .unwrap_or(Value::Null),
            ))
        }
        Expr::MetaAll(target) => {
            let target = as_value(eval(target, env)?)?;
            Ok(RValue::Val(Value::Object(target.metadata_entries())))
        }
        Expr::MetaAssign(target, metadata) => {
            let target = as_value(eval(target, env)?)?;
            let metadata = as_value(eval(metadata, env)?)?;
            match metadata {
                Value::Object(entries) => Ok(RValue::Val(target.with_metadata(entries))),
                other => Err(DwError::new(format!(
                    "metadata assignment requires an object, found {}",
                    other.type_name()
                ))),
            }
        }
        Expr::Annotated(annotations, inner) => {
            let value = as_value(eval(inner, env)?)?;
            let mut entries = value.metadata_entries();
            for (name, args) in annotations {
                let key = match env.lookup(name) {
                    Some(RValue::Annotation(key)) => key,
                    _ => return Err(DwError::new(format!("unknown annotation '{name}'"))),
                };
                if entries.iter().any(|(existing, _)| existing == &key) {
                    continue;
                }
                let argument = args
                    .iter()
                    .find(|(arg_name, _)| arg_name == "value")
                    .ok_or_else(|| DwError::new("annotation requires a 'value' argument"))?;
                let entry = as_value(eval(&argument.1, env)?)?;
                entries.push((key, entry));
            }
            Ok(RValue::Val(value.with_metadata(entries)))
        }
        Expr::TypeDecl(name, params, text) => {
            let declared = crate::types::parse_declaration(name, params.clone(), text)?;
            Ok(RValue::Val(Value::Type(Box::new(declared))))
        }
        Expr::UpdateCases(target, rules) => {
            let mut current = as_value(eval(target, env)?)?;
            for rule in rules {
                if !path_exists(&current, &rule.path) {
                    continue;
                }
                let old = path_value(&current, &rule.path);
                let mut local = env.extend("$".to_string(), RValue::Val(old.clone()));
                if let Some(binding) = &rule.binding {
                    local = local.extend(binding.clone(), RValue::Val(old));
                }
                let new = as_value(eval(&rule.body, &local)?)?;
                current = set_path_value(current, &rule.path, new)?;
            }
            Ok(RValue::Val(current))
        }
    }
}

/// Attaches an XML attribute object to a value without changing its data.
fn attach_xml_attributes(value: Value, attributes: Value) -> Result<Value, DwError> {
    match attributes {
        Value::Object(entries) => {
            let mut metadata = value.metadata_entries();
            metadata.retain(|(key, _)| key != crate::value::XML_ATTRIBUTES_KEY);
            metadata.push((
                crate::value::XML_ATTRIBUTES_KEY.to_string(),
                Value::Object(entries),
            ));
            Ok(value.with_metadata(metadata))
        }
        other => Err(DwError::new(format!(
            "XML attributes require an object, found {}",
            other.type_name()
        ))),
    }
}

/// Reports whether a single-value field path is present.
fn path_exists(value: &Value, path: &[String]) -> bool {
    let mut current = value;
    for segment in path {
        match current.unwrap_formatted() {
            Value::Object(_) => match current.get(segment) {
                Some(next) => current = next,
                None => return false,
            },
            _ => return false,
        }
    }
    true
}

/// Reads a value at a single-value field path.
fn path_value(value: &Value, path: &[String]) -> Value {
    let mut current = value;
    for segment in path {
        match current.unwrap_formatted() {
            Value::Object(_) => current = current.get(segment).unwrap_or(&Value::Null),
            _ => return Value::Null,
        }
    }
    current.clone()
}

/// Writes a value at a single-value field path.
fn set_path_value(value: Value, path: &[String], new: Value) -> Result<Value, DwError> {
    match path.split_first() {
        None => Ok(new),
        Some((segment, rest)) => match value {
            Value::Object(mut entries) => {
                if rest.is_empty() {
                    if let Some(slot) = entries.iter_mut().find(|(key, _)| key == segment) {
                        slot.1 = new;
                    } else {
                        entries.push((segment.clone(), new));
                    }
                } else {
                    let existing = entries
                        .iter()
                        .rev()
                        .find(|(key, _)| key == segment)
                        .map(|(_, item)| item.clone())
                        .unwrap_or(Value::Null);
                    let updated = set_path_value(existing, rest, new)?;
                    if let Some(slot) = entries.iter_mut().find(|(key, _)| key == segment) {
                        slot.1 = updated;
                    } else {
                        entries.push((segment.clone(), updated));
                    }
                }
                Ok(Value::Object(entries))
            }
            Value::Null => {
                let mut entries = Vec::new();
                let updated = set_path_value(Value::Null, rest, new)?;
                entries.push((segment.clone(), updated));
                Ok(Value::Object(entries))
            }
            other => Err(DwError::new(format!(
                "cannot update a path in {}",
                other.type_name()
            ))),
        },
    }
}

/// Returns the base type name before any generic arguments.
fn base_type_name(type_name: &str) -> String {
    type_name
        .split('<')
        .next()
        .unwrap_or(type_name)
        .trim()
        .to_string()
}

/// Resolves a type reference written in an `as` or `is` expression.
fn type_reference(type_name: &str, env: &Env) -> Result<TypeValue, DwError> {
    let base = base_type_name(type_name);
    if base == type_name {
        if let Some(declared) = declared_type(type_name, env) {
            return Ok(declared);
        }
    }
    crate::types::parse_type_text(type_name)
}

/// Reports whether an `as Type { ... }` map selects cast options rather than metadata.
fn is_cast_options(entries: &[(String, Value)], value: &Value, type_name: &str) -> bool {
    entries.iter().any(|(key, _)| match key.as_str() {
        "format" | "pattern" | "locale" | "timeZone" | "timezone" => true,
        "base" => type_name == "Binary",
        "unit" => matches!(value.unwrap_formatted(), Value::Period(_)),
        _ => false,
    })
}

/// Selects a field from an object, maps over an array, or propagates null.
fn select_field(target: &Value, field: &str) -> Result<Value, DwError> {
    let target = target.unwrap_formatted();
    match target {
        Value::Object(_) => Ok(target.get(field).cloned().unwrap_or(Value::Null)),
        Value::Date(_)
        | Value::DateTime(_)
        | Value::LocalDateTime(_)
        | Value::LocalTime(_)
        | Value::Time(_)
        | Value::Period(_) => target
            .temporal_field(field)
            .ok_or_else(|| DwError::new(format!("unknown date field '{field}'"))),
        Value::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(|item| match item {
                    Value::Object(_) => item.get(field).cloned().unwrap_or(Value::Null),
                    _ => Value::Null,
                })
                .collect(),
        )),
        Value::Null => Ok(Value::Null),
        other => Err(DwError::new(format!(
            "cannot select '{}' from {}",
            field,
            other.type_name()
        ))),
    }
}

/// Applies an index, including object keys, negative positions, and ranges.
fn eval_index(target: &Value, index: &Value) -> Result<Value, DwError> {
    let target = target.unwrap_formatted();
    let index = index.unwrap_formatted();
    match (target, index) {
        (Value::Object(_), Value::String(key)) => {
            Ok(target.get(key).cloned().unwrap_or(Value::Null))
        }
        (Value::Object(_), other) => Ok(target
            .get(&other.key_string())
            .cloned()
            .unwrap_or(Value::Null)),
        (_, Value::Array(indices)) => {
            if indices.is_empty() {
                return Ok(Value::Array(Vec::new()));
            }
            let length = target
                .len()
                .ok_or_else(|| DwError::new(format!("cannot index {}", target.type_name())))?
                as i64;
            let start = indices[0]
                .as_number()
                .and_then(|number| number.to_i64())
                .ok_or_else(|| DwError::new("array index must be an integer"))?;
            let end = indices[indices.len() - 1]
                .as_number()
                .and_then(|number| number.to_i64())
                .ok_or_else(|| DwError::new("array index must be an integer"))?;
            let start = if start < 0 { length + start } else { start };
            let end = if end < 0 { length + end } else { end };
            if start < 0 || end < 0 || start >= length || end >= length {
                return Ok(Value::Null);
            }
            let mut out = Vec::new();
            if start <= end {
                for position in start..=end {
                    if let Some(value) = target.get_index(position) {
                        out.push(value);
                    }
                }
            } else {
                let mut position = start;
                while position >= end {
                    if let Some(value) = target.get_index(position) {
                        out.push(value);
                    }
                    position -= 1;
                }
            }
            if matches!(target, Value::String(_)) {
                Ok(Value::String(out.iter().map(Value::key_string).collect()))
            } else {
                Ok(Value::Array(out))
            }
        }
        (_, Value::Number(number)) => {
            let index = number
                .to_i64()
                .ok_or_else(|| DwError::new("array index must be an integer"))?;
            target
                .get_index(index)
                .ok_or_else(|| DwError::new(format!("cannot index {}", target.type_name())))
        }
        (_, other) => Err(DwError::new(format!(
            "cannot index {} with {}",
            target.type_name(),
            other.type_name()
        ))),
    }
}

/// Reports whether an index is present for safe indexing.
fn index_exists(target: &Value, index: &Value) -> bool {
    match (target, index) {
        (Value::Object(_), Value::String(key)) => target.get(key).is_some(),
        (Value::Object(_), other) => target.get(&other.key_string()).is_some(),
        (Value::Array(items), Value::Number(number)) => number
            .to_i64()
            .map(|index| {
                let index = if index < 0 {
                    items.len() as i64 + index
                } else {
                    index
                };
                index >= 0 && (index as usize) < items.len()
            })
            .unwrap_or(false),
        (Value::String(text), Value::Number(number)) => number
            .to_i64()
            .map(|index| {
                let len = text.chars().count() as i64;
                let index = if index < 0 { len + index } else { index };
                index >= 0 && index < len
            })
            .unwrap_or(false),
        _ => false,
    }
}

/// Selects every value for a key at one level.
fn multi_select(target: &Value, key: &str) -> Value {
    let mut out = Vec::new();
    match target.unwrap_formatted() {
        Value::Object(entries) => {
            for (name, value) in entries {
                if name == key {
                    out.push(value.clone());
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                if let Value::Object(entries) = item.unwrap_formatted() {
                    for (name, value) in entries {
                        if name == key {
                            out.push(value.clone());
                        }
                    }
                }
            }
        }
        _ => return Value::Null,
    }
    if out.is_empty() {
        Value::Null
    } else {
        Value::Array(out)
    }
}

/// Selects every value for a key anywhere in an object or array.
fn descendant_select(target: &Value, key: &str) -> Result<Value, DwError> {
    match target.unwrap_formatted() {
        Value::Object(_) | Value::Array(_) => {}
        other => {
            return Err(DwError::new(format!(
                "descendant selection requires an object or array, found {}",
                other.type_name()
            )))
        }
    }
    let mut out = Vec::new();
    collect_descendants(target, key, &mut out);
    if out.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(Value::Array(out))
    }
}

/// Collects matching descendant values in document order.
fn collect_descendants(value: &Value, key: &str, out: &mut Vec<Value>) {
    match value.unwrap_formatted() {
        Value::Object(entries) => {
            for (name, value) in entries {
                if name == key {
                    out.push(value.clone());
                }
                collect_descendants(value, key, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_descendants(item, key, out);
            }
        }
        _ => {}
    }
}

/// Collects every value for a key at any depth, direct keys first.
fn descendant_multi(target: &Value, key: &str) -> Value {
    let mut out = Vec::new();
    collect_multi_descendants(target, key, &mut out);
    if out.is_empty() {
        Value::Null
    } else {
        Value::Array(out)
    }
}

fn collect_multi_descendants(value: &Value, key: &str, out: &mut Vec<Value>) {
    match value.unwrap_formatted() {
        Value::Object(entries) => {
            for (name, item) in entries {
                if name == key {
                    out.push(item.clone());
                }
            }
            for (_, item) in entries {
                collect_multi_descendants(item, key, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_multi_descendants(item, key, out);
            }
        }
        _ => {}
    }
}

/// Selects matching keys together with their values.
fn key_value_select(target: &Value, key: &str) -> Value {
    match target.unwrap_formatted() {
        Value::Object(entries) => {
            let matches = matching_entries(entries, key);
            if matches.is_empty() {
                Value::Null
            } else {
                Value::Object(matches)
            }
        }
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                if let Value::Object(entries) = item.unwrap_formatted() {
                    let matches = matching_entries(entries, key);
                    if !matches.is_empty() {
                        out.push(Value::Object(matches));
                    }
                }
            }
            if out.is_empty() {
                Value::Null
            } else {
                Value::Array(out)
            }
        }
        _ => Value::Null,
    }
}

/// Returns the ordered entries matching a key.
fn matching_entries(entries: &[(String, Value)], key: &str) -> Vec<(String, Value)> {
    entries
        .iter()
        .filter(|(name, _)| name == key)
        .cloned()
        .collect()
}

/// Reads one XML attribute or all attributes from a node value.
fn attribute_select(target: &Value, key: Option<&str>) -> Value {
    let entries = match target.unwrap_formatted() {
        Value::Object(entries) => entries,
        _ => return Value::Null,
    };
    match key {
        Some(key) => {
            let name = format!("@{key}");
            entries
                .iter()
                .rev()
                .find(|(entry, _)| entry == &name)
                .map(|(_, value)| value.clone())
                .unwrap_or(Value::Null)
        }
        None => {
            let attributes: Vec<(String, Value)> = entries
                .iter()
                .filter_map(|(name, value)| {
                    name.strip_prefix('@')
                        .map(|name| (name.to_string(), value.clone()))
                })
                .collect();
            if attributes.is_empty() {
                Value::Null
            } else {
                Value::Object(attributes)
            }
        }
    }
}

/// Reports whether an XML attribute selector is present.
fn attribute_exists(target: &Value, key: Option<&str>) -> bool {
    let entries = match target.unwrap_formatted() {
        Value::Object(entries) => entries,
        _ => return false,
    };
    match key {
        Some(key) => {
            let name = format!("@{key}");
            entries.iter().any(|(entry, _)| entry == &name)
        }
        None => entries.iter().any(|(name, _)| name.starts_with('@')),
    }
}

/// Filters an array or object using a predicate over `$`.
fn filter_select(target: &Value, predicate: &Expr, env: &Env) -> Result<Value, DwError> {
    match target.unwrap_formatted() {
        Value::Array(items) => {
            let mut out = Vec::new();
            for item in items {
                let local = env.extend("$".to_string(), RValue::Val(item.clone()));
                if as_value(eval(predicate, &local)?)?.truthy() {
                    out.push(item.clone());
                }
            }
            Ok(if out.is_empty() {
                Value::Null
            } else {
                Value::Array(out)
            })
        }
        Value::Object(entries) => {
            let mut out = Vec::new();
            for (key, value) in entries {
                let local = env.extend("$".to_string(), RValue::Val(value.clone()));
                if as_value(eval(predicate, &local)?)?.truthy() {
                    out.push((key.clone(), value.clone()));
                }
            }
            Ok(if out.is_empty() {
                Value::Null
            } else {
                Value::Object(out)
            })
        }
        other => Err(DwError::new(format!("cannot filter {}", other.type_name()))),
    }
}

/// Evaluates a postfix non-null assertion over a selector.
fn eval_assert(inner: &Expr, env: &Env) -> Result<Value, DwError> {
    match inner {
        Expr::Select(target, field) => {
            let target = as_value(eval(target, env)?)?;
            target
                .get(field)
                .cloned()
                .ok_or_else(|| DwError::new(format!("no key named '{field}'")))
        }
        Expr::Index(target, index) => {
            let target = as_value(eval(target, env)?)?;
            let index = as_value(eval(index, env)?)?;
            if index_exists(&target, &index) {
                eval_index(&target, &index)
            } else {
                Err(DwError::new("index out of bounds"))
            }
        }
        Expr::AttrSelect(target, key) => {
            let target = as_value(eval(target, env)?)?;
            let key = key
                .as_deref()
                .ok_or_else(|| DwError::new("attribute assertion requires a name"))?;
            if attribute_exists(&target, Some(key)) {
                Ok(attribute_select(&target, Some(key)))
            } else {
                Err(DwError::new(format!("no attribute named '{key}'")))
            }
        }
        _ => Err(DwError::new("assertion requires a selector")),
    }
}

/// Implements `>>` for array prepending and date-time zone conversion.
fn prepend(left: Value, right: Value) -> Result<RValue, DwError> {
    let left = left.unwrap_formatted().clone();
    let right = right.unwrap_formatted().clone();
    match right {
        Value::Array(mut items) => {
            items.insert(0, left);
            Ok(RValue::Val(Value::Array(items)))
        }
        Value::TimeZone(zone) => match left {
            Value::DateTime(value) => Ok(RValue::Val(Value::DateTime(
                crate::temporal::date_time_in_zone(&value, &zone)?,
            ))),
            other => Err(DwError::new(format!(
                "cannot prepend a time zone to {}",
                other.type_name()
            ))),
        },
        Value::String(name) => match left {
            Value::DateTime(value) => {
                let zone = crate::temporal::Zone::parse(&name)
                    .filter(crate::temporal::zone_is_known)
                    .ok_or_else(|| DwError::new(format!("unknown time zone '{name}'")))?;
                let target = crate::temporal::Zone::offset(zone.seconds());
                Ok(RValue::Val(Value::DateTime(
                    crate::temporal::date_time_in_zone(&value, &target)?,
                )))
            }
            other => Err(DwError::new(format!(
                "cannot prepend a time zone to {}",
                other.type_name()
            ))),
        },
        other => Err(DwError::new(format!(
            "cannot prepend to {}",
            other.type_name()
        ))),
    }
}

/// Compares values by coercing compatible scalar types.
fn coercing_equal(left: &Value, right: &Value) -> bool {
    let left = left.unwrap_formatted();
    let right = right.unwrap_formatted();
    match (left, right) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| coercing_equal(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter().zip(b.iter()).all(|((ka, va), (kb, vb))| {
                    coercing_equal(&Value::String(ka.clone()), &Value::String(kb.clone()))
                        && coercing_equal(va, vb)
                })
        }
        _ if left == right => true,
        (Value::Null, _) | (_, Value::Null) => false,
        (Value::Number(a), Value::Number(b)) => a == b,
        (Value::Number(a), Value::String(b)) | (Value::String(b), Value::Number(a)) => {
            Number::parse(b).map(|b| &b == a).unwrap_or(false)
        }
        (Value::Bool(a), Value::String(b)) | (Value::String(b), Value::Bool(a)) => {
            let expected = if *a { "true" } else { "false" };
            b.eq_ignore_ascii_case(expected)
        }
        (Value::String(text), other) | (other, Value::String(text)) if is_temporal(other) => {
            temporal_string(other, None) == *text
        }
        _ => false,
    }
}

/// Reports whether a value is a temporal or period value.
fn is_temporal(value: &Value) -> bool {
    matches!(
        value,
        Value::Date(_)
            | Value::DateTime(_)
            | Value::LocalDateTime(_)
            | Value::LocalTime(_)
            | Value::Time(_)
            | Value::TimeZone(_)
            | Value::Period(_)
    )
}

/// Evaluates the first matching arm of a `match` expression.
fn eval_match(subject: &Expr, arms: &[(MatchPattern, Expr)], env: &Env) -> Result<RValue, DwError> {
    let value = match eval(subject, env)? {
        RValue::Val(value) => value,
        RValue::Regex(pattern) => Value::Regex(pattern),
        _ => return Err(DwError::new("match subject cannot be a function")),
    };
    let base = env.extend("$".to_string(), RValue::Val(value.clone()));
    for (pattern, body) in arms {
        if let Some(bindings) = match_pattern(pattern, &value, &base)? {
            let mut arm_env = base.clone();
            for (name, value) in bindings {
                arm_env = arm_env.extend(name, RValue::Val(value));
            }
            return eval(body, &arm_env);
        }
    }
    Err(DwError::new("no case matched"))
}

/// Matches one pattern against a value and returns any variable bindings.
fn match_pattern(
    pattern: &MatchPattern,
    value: &Value,
    env: &Env,
) -> Result<Option<Vec<(String, Value)>>, DwError> {
    let bindings = match pattern {
        MatchPattern::Else => Some(Vec::new()),
        MatchPattern::Bind(name) => Some(vec![(name.clone(), value.clone())]),
        MatchPattern::Literal(literal) => match_literal(literal, value),
        MatchPattern::Type { binding, type_name } => {
            if is_type(value, type_name) {
                Some(bind_binding(binding, value))
            } else {
                None
            }
        }
        MatchPattern::NamedLiteral { binding, literal } => {
            match_literal(literal, value).map(|_| vec![(binding.clone(), value.clone())])
        }
        MatchPattern::Guard { binding, condition } => {
            let local = env.extend(binding.clone(), RValue::Val(value.clone()));
            let condition = as_value(eval(condition, &local)?)?;
            if condition.truthy() {
                Some(vec![(binding.clone(), value.clone())])
            } else {
                None
            }
        }
        MatchPattern::Regex { binding, pattern } => {
            match_regex(pattern, value)?.map(|captures| bind_binding(binding, &captures))
        }
        MatchPattern::Array(items) => match value {
            Value::Array(values) if values.len() == items.len() => {
                let mut all = Vec::new();
                for (item, value) in items.iter().zip(values.iter()) {
                    let Some(bindings) = match_pattern(item, value, env)? else {
                        return Ok(None);
                    };
                    all.extend(bindings);
                }
                Some(all)
            }
            _ => None,
        },
        MatchPattern::ArrayCons { head, tail } => match value {
            Value::Array(values) if !values.is_empty() => {
                let mut all = match match_pattern(head, &values[0], env)? {
                    Some(bindings) => bindings,
                    None => return Ok(None),
                };
                let tail_value = Value::Array(values[1..].to_vec());
                match match_pattern(tail, &tail_value, env)? {
                    Some(bindings) => all.extend(bindings),
                    None => return Ok(None),
                }
                Some(all)
            }
            _ => None,
        },
        MatchPattern::ObjectCons {
            key,
            value: value_name,
            tail,
        } => match value {
            Value::Object(entries) if !entries.is_empty() => Some(vec![
                (key.clone(), Value::String(entries[0].0.clone())),
                (value_name.clone(), entries[0].1.clone()),
                (tail.clone(), Value::Object(entries[1..].to_vec())),
            ]),
            _ => None,
        },
        MatchPattern::EmptyObject => match value {
            Value::Object(entries) if entries.is_empty() => Some(Vec::new()),
            _ => None,
        },
    };
    Ok(bindings)
}

/// Adds an optional pattern binding.
fn bind_binding(binding: &Option<String>, value: &Value) -> Vec<(String, Value)> {
    binding
        .as_ref()
        .map(|name| vec![(name.clone(), value.clone())])
        .unwrap_or_default()
}

/// Matches a literal pattern expression.
fn match_literal(pattern: &Expr, value: &Value) -> Option<Vec<(String, Value)>> {
    match pattern {
        Expr::Null => matches!(value, Value::Null).then(Vec::new),
        Expr::Bool(expected) => match value {
            Value::Bool(actual) if actual == expected => Some(Vec::new()),
            _ => None,
        },
        Expr::Number(expected) => match value {
            Value::Number(actual) if actual == expected => Some(Vec::new()),
            _ => None,
        },
        Expr::String(expected) => match value {
            Value::String(actual) if actual == expected => Some(Vec::new()),
            _ => None,
        },
        _ => None,
    }
}

/// Matches a regular-expression pattern and returns its capture array.
fn match_regex(pattern: &str, value: &Value) -> Result<Option<Value>, DwError> {
    let text = match value {
        Value::String(text) => text,
        _ => return Ok(None),
    };
    let regex = regex::Regex::new(&format!("^(?:{pattern})$"))
        .map_err(|error| DwError::new(format!("invalid regex: {error}")))?;
    let captures = match regex.captures(text) {
        Some(captures) => captures,
        None => return Ok(None),
    };
    let mut groups = Vec::new();
    if let Some(full) = captures.get(0) {
        groups.push(Value::String(full.as_str().to_string()));
    }
    for group in captures.iter().skip(1) {
        groups.push(match group {
            Some(matched) => Value::String(matched.as_str().to_string()),
            None => Value::Null,
        });
    }
    Ok(Some(Value::Array(groups)))
}

/// Evaluates a call, wrapping implicit-lambda arguments for built-in functions.
fn eval_call(callee: &Expr, args: &[Expr], env: &Env) -> Result<RValue, DwError> {
    let callee = eval(callee, env)?;
    match callee {
        RValue::Builtin(name) => {
            let positions = stdlib::lambda_positions(name);
            let mut values = Vec::with_capacity(args.len());
            for (index, arg) in args.iter().enumerate() {
                let expr = if positions.contains(&index)
                    && !matches!(arg, Expr::Lambda(..))
                    && contains_placeholder(arg)
                {
                    Expr::Lambda(
                        vec![
                            Param {
                                name: "$".to_string(),
                                default: None,
                                type_name: None,
                            },
                            Param {
                                name: "$$".to_string(),
                                default: None,
                                type_name: None,
                            },
                        ],
                        Box::new(arg.clone()),
                    )
                } else {
                    arg.clone()
                };
                values.push(eval(&expr, env)?);
            }
            stdlib::call_rvalue(name, &values)
        }
        RValue::Func(closure) => {
            let values = eval_args(args, env)?;
            let required = closure
                .params
                .iter()
                .filter(|param| param.default.is_none())
                .count();
            if values.len() < required {
                return Err(DwError::new("too few arguments for function"));
            }
            if values.len() > closure.params.len() {
                return Err(DwError::new("too many arguments for function"));
            }
            call_closure(&closure, &values)
        }
        RValue::Overloads(overloads) => {
            let values = eval_args(args, env)?;
            let closure = select_overload(&overloads, &values)
                .ok_or_else(|| DwError::new("no matching function overload"))?;
            call_closure(closure, &values)
        }
        RValue::Sequence(functions, left_to_right) => {
            let values = eval_args(args, env)?;
            call_sequence(&functions, left_to_right, &values)
        }
        RValue::FunctionList(_) | RValue::Regex(_) | RValue::Annotation(_) | RValue::Val(_) => {
            Err(DwError::new("value is not callable"))
        }
    }
}

/// Evaluates every argument expression in order.
fn eval_args(args: &[Expr], env: &Env) -> Result<Vec<RValue>, DwError> {
    let mut values = Vec::with_capacity(args.len());
    for arg in args {
        values.push(eval(arg, env)?);
    }
    Ok(values)
}

/// Calls a closure, applying defaults for omitted arguments.
fn call_closure(closure: &Closure, args: &[RValue]) -> Result<RValue, DwError> {
    let required = closure
        .params
        .iter()
        .filter(|param| param.default.is_none())
        .count();
    let _ = required;
    check_bounds(closure, args)?;
    let leading = closure
        .params
        .first()
        .map(|param| param.default.is_some())
        .unwrap_or(false);
    let offset = if leading {
        closure.params.len().saturating_sub(args.len())
    } else {
        0
    };
    let mut env = closure.env.clone();
    for (index, param) in closure.params.iter().enumerate() {
        let value = match args.get(index.wrapping_sub(offset)) {
            Some(value) if index >= offset => value.clone(),
            _ => match &param.default {
                Some(default) => eval(default, &env)?,
                None => RValue::Val(Value::Null),
            },
        };
        env = env.extend(param.name.clone(), value);
    }
    eval(&closure.body, &env)
}

/// Reports whether a parameter type mentions a generic type parameter.
fn mentions_type_param(type_name: &str, type_params: &[crate::ast::TypeParamDef]) -> bool {
    type_params.iter().any(|param| {
        type_name
            .split(|character: char| !character.is_alphanumeric() && character != '_')
            .any(|word| word == param.name)
    })
}

/// Checks generic upper bounds against the supplied arguments.
fn check_bounds(closure: &Closure, args: &[RValue]) -> Result<(), DwError> {
    for type_param in &closure.type_params {
        let Some(bound) = &type_param.bound else {
            continue;
        };
        for (index, param) in closure.params.iter().enumerate() {
            let Some(type_name) = &param.type_name else {
                continue;
            };
            if !mentions_type_param(type_name, std::slice::from_ref(type_param)) {
                continue;
            }
            if let Some(RValue::Val(value)) = args.get(index) {
                if !value_satisfies_bound(value, bound) {
                    return Err(DwError::new(format!(
                        "value does not satisfy the bound for type parameter '{}'",
                        type_param.name
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Tests a runtime value against a single simple bound name.
fn value_satisfies_bound(value: &Value, bound: &str) -> bool {
    match crate::types::parse_type_text(bound) {
        Ok(type_value) => is_resolved(value, &type_value),
        Err(_) => is_type(value, bound),
    }
}

/// Calls a runtime function value with already evaluated arguments.
pub fn call_value(callee: &RValue, args: &[RValue]) -> Result<RValue, DwError> {
    match callee {
        RValue::Builtin(name) => stdlib::call_rvalue(name, args),
        RValue::Func(closure) => call_closure(closure, args),
        RValue::Overloads(overloads) => {
            let closure = select_overload(overloads, args)
                .ok_or_else(|| DwError::new("no matching function overload"))?;
            call_closure(closure, args)
        }
        RValue::Sequence(functions, left_to_right) => {
            call_sequence(functions, *left_to_right, args)
        }
        RValue::FunctionList(_) | RValue::Regex(_) | RValue::Annotation(_) | RValue::Val(_) => {
            Err(DwError::new("value is not callable"))
        }
    }
}

fn call_sequence(
    functions: &[RValue],
    left_to_right: bool,
    args: &[RValue],
) -> Result<RValue, DwError> {
    let mut current = args.first().cloned().unwrap_or(RValue::Val(Value::Null));
    if left_to_right {
        for function in functions {
            current = call_value(function, &[current])?;
        }
    } else {
        for function in functions.iter().rev() {
            current = call_value(function, &[current])?;
        }
    }
    Ok(current)
}

/// Chooses the best overload for the supplied arguments.
fn select_overload<'a>(overloads: &'a [Rc<Closure>], args: &[RValue]) -> Option<&'a Rc<Closure>> {
    let mut best: Option<(&Rc<Closure>, i32)> = None;
    for closure in overloads {
        let required = closure
            .params
            .iter()
            .filter(|param| param.default.is_none())
            .count();
        if args.len() < required || args.len() > closure.params.len() {
            continue;
        }
        let mut score = 0i32;
        let mut compatible = true;
        for (arg, param) in args.iter().zip(closure.params.iter()) {
            match &param.type_name {
                Some(type_name) if mentions_type_param(type_name, &closure.type_params) => {
                    score += 1;
                }
                Some(type_name) => {
                    if type_matches(arg, type_name) {
                        score += 2;
                    } else {
                        compatible = false;
                        break;
                    }
                }
                None => score += 1,
            }
        }
        if compatible
            && best
                .map(|(_, best_score)| score > best_score)
                .unwrap_or(true)
        {
            best = Some((closure, score));
        }
    }
    best.map(|(closure, _)| closure)
}

/// Reports whether a runtime value satisfies a declared parameter type.
fn type_matches(value: &RValue, type_name: &str) -> bool {
    match type_name {
        "Any" => true,
        "Function" => matches!(
            value,
            RValue::Func(_) | RValue::Overloads(_) | RValue::Builtin(_) | RValue::Sequence(_, _)
        ),
        "Regex" => matches!(value, RValue::Regex(_)),
        _ => match value {
            RValue::Val(value) => is_type(value, type_name),
            _ => false,
        },
    }
}

/// Calls a function and requires a plain value result.
pub fn invoke(callee: &RValue, args: &[RValue]) -> Result<Value, DwError> {
    match call_value(callee, args)? {
        RValue::Val(value) => Ok(value),
        _ => Err(DwError::new("function returned a function")),
    }
}

/// Returns the default value for a closure parameter, when present.
pub fn default_value(callee: &RValue, index: usize) -> Result<Option<Value>, DwError> {
    if let RValue::Func(closure) = callee {
        if let Some(param) = closure.params.get(index) {
            if let Some(default) = &param.default {
                return Ok(Some(as_value(eval(default, &closure.env)?)?));
            }
        }
    }
    Ok(None)
}

/// Converts a runtime value to a plain value, rejecting functions and regexes.
pub fn as_value(value: RValue) -> Result<Value, DwError> {
    match value {
        RValue::Val(value) => Ok(value),
        RValue::Regex(_) => Err(DwError::new("expected a value, found a regular expression")),
        _ => Err(DwError::new("expected a value, found a function")),
    }
}

/// Evaluates a binary operator, with short-circuiting for `and` and `or`.
fn eval_binary(op: BinOp, left: &Expr, right: &Expr, env: &Env) -> Result<RValue, DwError> {
    if op == BinOp::And {
        let left = as_value(eval(left, env)?)?;
        if !left.truthy() {
            return Ok(RValue::Val(Value::Bool(false)));
        }
        let right = as_value(eval(right, env)?)?;
        return Ok(RValue::Val(Value::Bool(right.truthy())));
    }
    if op == BinOp::Or {
        let left = as_value(eval(left, env)?)?;
        if left.truthy() {
            return Ok(RValue::Val(Value::Bool(true)));
        }
        let right = as_value(eval(right, env)?)?;
        return Ok(RValue::Val(Value::Bool(right.truthy())));
    }

    let left = as_value(eval(left, env)?)?;
    let right = as_value(eval(right, env)?)?;
    match op {
        BinOp::Add => add(left, right),
        BinOp::Subtract => subtract(left, right),
        BinOp::Multiply => numeric_binary(&left, &right, |a, b| a.mul(b)),
        BinOp::Divide => match (numeric_operand(&left), numeric_operand(&right)) {
            (Some(a), Some(b)) => a
                .div(&b)
                .map(|n| RValue::Val(Value::Number(n)))
                .ok_or_else(|| DwError::new("division by zero")),
            _ => Err(DwError::new("division requires numbers")),
        },
        BinOp::Modulo => match (numeric_operand(&left), numeric_operand(&right)) {
            (Some(a), Some(b)) => match a.rem(&b) {
                Some(number) => Ok(RValue::Val(Value::Number(number))),
                None => Err(DwError::new("division by zero")),
            },
            _ => Err(DwError::new("modulo requires numbers")),
        },
        BinOp::Concat => concat(left, right),
        BinOp::Append => match left {
            Value::Array(mut items) => {
                items.push(right);
                Ok(RValue::Val(Value::Array(items)))
            }
            other => Err(DwError::new(format!(
                "cannot append to {}",
                other.type_name()
            ))),
        },
        BinOp::Prepend => prepend(left, right),
        BinOp::Difference => difference(left, right),
        BinOp::Equal => Ok(RValue::Val(Value::Bool(
            left.unwrap_formatted() == right.unwrap_formatted(),
        ))),
        BinOp::CoercingEqual => Ok(RValue::Val(Value::Bool(coercing_equal(&left, &right)))),
        BinOp::NotEqual => Ok(RValue::Val(Value::Bool(
            left.unwrap_formatted() != right.unwrap_formatted(),
        ))),
        BinOp::Less | BinOp::LessEqual | BinOp::Greater | BinOp::GreaterEqual => {
            let ordering = compare_values(&left, &right).ok_or_else(|| {
                DwError::new(format!(
                    "cannot compare {} with {}",
                    left.type_name(),
                    right.type_name()
                ))
            })?;
            let result = match op {
                BinOp::Less => ordering.is_lt(),
                BinOp::LessEqual => ordering.is_le(),
                BinOp::Greater => ordering.is_gt(),
                BinOp::GreaterEqual => ordering.is_ge(),
                _ => unreachable!(),
            };
            Ok(RValue::Val(Value::Bool(result)))
        }
        BinOp::And | BinOp::Or => unreachable!(),
    }
}

fn period_default_number(period: &crate::temporal::Period) -> Number {
    if period.date_based {
        Number::from_i64(period.years * 12 + period.months)
    } else {
        period.time_seconds.clone()
    }
}

fn period_plus(left: &crate::temporal::Period, right: &crate::temporal::Period) -> Number {
    period_default_number(left).add(&period_default_number(right))
}

fn local_time_seconds(time: &crate::temporal::LocalTime) -> i64 {
    time.hour as i64 * 3600 + time.minute as i64 * 60 + time.second as i64
}

fn time_seconds(time: &crate::temporal::Time) -> Number {
    let base = local_time_seconds(&time.time) - time.zone.seconds() as i64;
    let mut value = Number::from_i64(base);
    if time.time.nano != 0 {
        if let Some(fraction) =
            Number::from_i64(time.time.nano as i64).div(&Number::from_i64(1_000_000_000))
        {
            value = value.add(&fraction);
        }
    }
    value
}

fn add_period(
    value: &Value,
    period: &crate::temporal::Period,
    subtract: bool,
) -> Result<Option<Value>, DwError> {
    let result = match value {
        Value::Date(date) => {
            let date = if subtract {
                crate::temporal::subtract_period_from_date(date, period)?
            } else {
                crate::temporal::add_period_to_date(date, period)?
            };
            Value::Date(date)
        }
        Value::LocalTime(time) => {
            let time = if subtract {
                let mut negated = period.clone();
                negated.years = -negated.years;
                negated.months = -negated.months;
                negated.days = -negated.days;
                negated.time_seconds = negated.time_seconds.neg();
                crate::temporal::add_period_to_local_time(time, &negated)?
            } else {
                crate::temporal::add_period_to_local_time(time, period)?
            };
            Value::LocalTime(time)
        }
        Value::Time(time) => {
            let time = if subtract {
                let mut negated = period.clone();
                negated.years = -negated.years;
                negated.months = -negated.months;
                negated.days = -negated.days;
                negated.time_seconds = negated.time_seconds.neg();
                crate::temporal::add_period_to_time(time, &negated)?
            } else {
                crate::temporal::add_period_to_time(time, period)?
            };
            Value::Time(time)
        }
        Value::LocalDateTime(value) => {
            let value = if subtract {
                crate::temporal::subtract_period_from_local_date_time(value, period)?
            } else {
                crate::temporal::add_period_to_local_date_time(value, period)?
            };
            Value::LocalDateTime(value)
        }
        Value::DateTime(value) => {
            let value = if subtract {
                crate::temporal::subtract_period_from_date_time(value, period)?
            } else {
                crate::temporal::add_period_to_date_time(value, period)?
            };
            Value::DateTime(value)
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}

/// Implements `+`, including array append and numeric-string coercion.
fn add(left: Value, right: Value) -> Result<RValue, DwError> {
    // Arithmetic consumes the ISO value and produces a fresh unformatted result.
    let left = left.unwrap_formatted().clone();
    let right = right.unwrap_formatted().clone();
    if let Value::Array(mut items) = left {
        items.push(right);
        return Ok(RValue::Val(Value::Array(items)));
    }
    if let (Value::Period(a), Value::Period(b)) = (&left, &right) {
        return Ok(RValue::Val(Value::Number(period_plus(a, b))));
    }
    if let Value::Period(period) = &right {
        if let Some(value) = add_period(&left, period, false)? {
            return Ok(RValue::Val(value));
        }
    }
    if let Value::Period(period) = &left {
        if let Some(value) = add_period(&right, period, false)? {
            return Ok(RValue::Val(value));
        }
    }
    if matches!(right, Value::Array(_)) {
        return Err(DwError::new("cannot add an array to a scalar"));
    }
    if let (Some(a), Some(b)) = (numeric_operand(&left), numeric_operand(&right)) {
        return Ok(RValue::Val(Value::Number(a.add(&b))));
    }
    Err(DwError::new(format!(
        "cannot add {} and {}",
        left.type_name(),
        right.type_name()
    )))
}

/// Implements `-`, including array removal and numeric-string coercion.
fn subtract(left: Value, right: Value) -> Result<RValue, DwError> {
    // Arithmetic consumes the ISO value and produces a fresh unformatted result.
    let left = left.unwrap_formatted().clone();
    let right = right.unwrap_formatted().clone();
    if let Value::Array(items) = left {
        let filtered = items
            .into_iter()
            .filter(|item| *item != right)
            .collect::<Vec<_>>();
        return Ok(RValue::Val(Value::Array(filtered)));
    }
    match (&left, &right) {
        (Value::Date(a), Value::Date(b)) => {
            let days = crate::temporal::date_difference(b, a)?;
            return Ok(RValue::Val(Value::Period(
                crate::temporal::duration_period(Number::from_i64(days * 86_400)),
            )));
        }
        (Value::DateTime(a), Value::DateTime(b)) => {
            let seconds = crate::temporal::date_time_difference(b, a)?;
            return Ok(RValue::Val(Value::Period(
                crate::temporal::duration_period(seconds),
            )));
        }
        (Value::LocalDateTime(a), Value::LocalDateTime(b)) => {
            let seconds = crate::temporal::local_date_time_difference(b, a)?;
            return Ok(RValue::Val(Value::Period(
                crate::temporal::duration_period(seconds),
            )));
        }
        (Value::Time(a), Value::Time(b)) => {
            let left = time_seconds(a);
            let right = time_seconds(b);
            return Ok(RValue::Val(Value::Period(
                crate::temporal::duration_period(left.sub(&right)),
            )));
        }
        (Value::LocalTime(a), Value::LocalTime(b)) => {
            let left = Number::from_i64(local_time_seconds(a));
            let right = Number::from_i64(local_time_seconds(b));
            return Ok(RValue::Val(Value::Period(
                crate::temporal::duration_period(left.sub(&right)),
            )));
        }
        (Value::Period(a), Value::Period(b)) => {
            return Ok(RValue::Val(Value::Number(
                period_default_number(a).sub(&period_default_number(b)),
            )));
        }
        (_, Value::Period(period)) => {
            if let Some(value) = add_period(&left, period, true)? {
                return Ok(RValue::Val(value));
            }
        }
        _ => {}
    }
    match (numeric_operand(&left), numeric_operand(&right)) {
        (Some(a), Some(b)) => Ok(RValue::Val(Value::Number(a.sub(&b)))),
        _ => Err(DwError::new(format!(
            "cannot subtract {} from {}",
            right.type_name(),
            left.type_name()
        ))),
    }
}

/// Applies a numeric operation to two values that can be coerced to numbers.
fn numeric_binary<F>(left: &Value, right: &Value, f: F) -> Result<RValue, DwError>
where
    F: FnOnce(&Number, &Number) -> Number,
{
    match (numeric_operand(left), numeric_operand(right)) {
        (Some(a), Some(b)) => Ok(RValue::Val(Value::Number(f(&a, &b)))),
        _ => Err(DwError::new("arithmetic requires numbers")),
    }
}

/// Returns a number for numeric values and numeric strings.
fn numeric_operand(value: &Value) -> Option<Number> {
    match value {
        Value::Number(number) => Some(number.clone()),
        Value::String(text) => Number::parse(text),
        _ => None,
    }
}

/// Implements `--` for arrays and objects.
fn difference(left: Value, right: Value) -> Result<RValue, DwError> {
    let left = left.unwrap_formatted().clone();
    let right = right.unwrap_formatted().clone();
    match left {
        Value::Array(items) => {
            let removed = match &right {
                Value::Array(values) => values.clone(),
                other => vec![other.clone()],
            };
            Ok(RValue::Val(Value::Array(
                items
                    .into_iter()
                    .filter(|item| !removed.iter().any(|value| value == item))
                    .collect(),
            )))
        }
        Value::Object(entries) => {
            let keys = match &right {
                Value::Array(values) => values.iter().map(Value::key_string).collect::<Vec<_>>(),
                other => vec![other.key_string()],
            };
            Ok(RValue::Val(Value::Object(
                entries
                    .into_iter()
                    .filter(|(key, _)| !keys.iter().any(|removed| removed == key))
                    .collect(),
            )))
        }
        other => Err(DwError::new(format!(
            "cannot subtract from {}",
            other.type_name()
        ))),
    }
}

/// Concatenates two values using `++` semantics.
pub fn concat_values(left: Value, right: Value) -> Result<Value, DwError> {
    match concat(left, right)? {
        RValue::Val(value) => Ok(value),
        _ => Err(DwError::new("concatenation produced a function")),
    }
}

/// Removes values using `--` semantics.
pub fn difference_values(left: Value, right: Value) -> Result<Value, DwError> {
    match difference(left, right)? {
        RValue::Val(value) => Ok(value),
        _ => Err(DwError::new("difference produced a function")),
    }
}

/// Implements `++` for arrays, objects, and scalars.
fn concat(left: Value, right: Value) -> Result<RValue, DwError> {
    let left = left.unwrap_formatted().clone();
    let right = right.unwrap_formatted().clone();
    if matches!(left, Value::Null) || matches!(right, Value::Null) {
        return Err(DwError::new("cannot concatenate null"));
    }
    match (&left, &right) {
        (Value::Date(date), Value::LocalTime(time)) => {
            return Ok(RValue::Val(Value::LocalDateTime(
                crate::temporal::LocalDateTime {
                    date: *date,
                    time: *time,
                },
            )));
        }
        (Value::LocalTime(time), Value::Date(date)) => {
            return Ok(RValue::Val(Value::LocalDateTime(
                crate::temporal::LocalDateTime {
                    date: *date,
                    time: *time,
                },
            )));
        }
        (Value::Date(date), Value::Time(time)) => {
            return Ok(RValue::Val(Value::DateTime(crate::temporal::DateTime {
                date: *date,
                time: time.time,
                zone: time.zone.clone(),
            })));
        }
        (Value::Time(time), Value::Date(date)) => {
            return Ok(RValue::Val(Value::DateTime(crate::temporal::DateTime {
                date: *date,
                time: time.time,
                zone: time.zone.clone(),
            })));
        }
        _ => {}
    }
    match (left, right) {
        (Value::Array(mut a), Value::Array(b)) => {
            a.extend(b);
            Ok(RValue::Val(Value::Array(a)))
        }
        (Value::Object(mut a), Value::Object(b)) => {
            a.extend(b);
            Ok(RValue::Val(Value::Object(a)))
        }
        (Value::String(a), b) if is_scalar(&b) => {
            Ok(RValue::Val(Value::String(a + &b.key_string())))
        }
        (a, Value::String(b)) if is_scalar(&a) => {
            Ok(RValue::Val(Value::String(a.key_string() + &b)))
        }
        (Value::Number(a), Value::Number(b)) => {
            Ok(RValue::Val(Value::String(format!("{}{}", a, b))))
        }
        (Value::Number(a), Value::Bool(b)) => Ok(RValue::Val(Value::String(format!("{}{}", a, b)))),
        (Value::Bool(a), Value::Number(b)) => Ok(RValue::Val(Value::String(format!("{}{}", a, b)))),
        (Value::Bool(a), Value::Bool(b)) => Ok(RValue::Val(Value::String(format!("{}{}", a, b)))),
        (a, b) => Err(DwError::new(format!(
            "cannot concatenate {} and {}",
            a.type_name(),
            b.type_name()
        ))),
    }
}

/// Reports whether a value can take part in scalar concatenation.
fn is_scalar(value: &Value) -> bool {
    matches!(value, Value::String(_) | Value::Number(_) | Value::Bool(_))
}

/// Compares two values, coercing numeric strings to numbers.
fn compare_values(left: &Value, right: &Value) -> Option<std::cmp::Ordering> {
    let left = left.unwrap_formatted();
    let right = right.unwrap_formatted();
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => Some(a.cmp(b)),
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        (Value::Bool(a), Value::Bool(b)) => Some(a.cmp(b)),
        (Value::Date(a), Value::Date(b)) => a.partial_cmp(b),
        (Value::DateTime(a), Value::DateTime(b)) => a.partial_cmp(b),
        (Value::LocalDateTime(a), Value::LocalDateTime(b)) => a.partial_cmp(b),
        (Value::LocalTime(a), Value::LocalTime(b)) => a.partial_cmp(b),
        (Value::Time(a), Value::Time(b)) => a.partial_cmp(b),
        (Value::Number(a), Value::String(b)) => Number::parse(b).map(|b| a.cmp(&b)),
        (Value::String(a), Value::Number(b)) => Number::parse(a).map(|a| a.cmp(b)),
        _ => None,
    }
}

/// Tests a value against a DataWeave type name.
fn is_type(value: &Value, type_name: &str) -> bool {
    let value = value.unwrap_formatted();
    let base = type_name.split('{').next().unwrap_or(type_name).trim();
    match base {
        "Any" => true,
        "Number" => matches!(value, Value::Number(_)),
        "Integer" => value
            .as_number()
            .map(|number| number.is_integer())
            .unwrap_or(false),
        "Decimal" => value
            .as_number()
            .map(|number| !number.is_integer())
            .unwrap_or(false),
        "String" => matches!(value, Value::String(_)),
        "Boolean" => matches!(value, Value::Bool(_)),
        "Array" => matches!(value, Value::Array(_)),
        "Object" => matches!(value, Value::Object(_)),
        "Null" => matches!(value, Value::Null),
        "Date" => matches!(value, Value::Date(_)),
        "DateTime" => matches!(value, Value::DateTime(_)),
        "LocalDateTime" => matches!(value, Value::LocalDateTime(_)),
        "LocalTime" => matches!(value, Value::LocalTime(_)),
        "Time" => matches!(value, Value::Time(_)),
        "TimeZone" => matches!(value, Value::TimeZone(_)),
        "Period" => matches!(value, Value::Period(_)),
        "Binary" => matches!(value, Value::Binary(_)),
        "Regex" => matches!(value, Value::Regex(_)),
        "Uri" | "URI" => matches!(value, Value::Uri(_)),
        "Key" => matches!(value, Value::Key(_)),
        "Type" => matches!(value, Value::Type(_)),
        _ => false,
    }
}

/// Returns a declared type bound to `name`, if any.
fn declared_type(name: &str, env: &Env) -> Option<TypeValue> {
    match env.lookup(name) {
        Some(RValue::Val(Value::Type(value))) => Some((*value).clone()),
        _ => None,
    }
}

/// Expands aliases and forward references in a type expression.
fn resolve_type(value: &TypeValue, env: &Env, depth: usize) -> Result<TypeValue, DwError> {
    resolve_type_sub(value, env, depth, &HashMap::new())
}

/// Expands aliases while substituting generic type parameters.
fn resolve_type_sub(
    value: &TypeValue,
    env: &Env,
    depth: usize,
    substitutions: &HashMap<String, TypeValue>,
) -> Result<TypeValue, DwError> {
    if depth > 64 {
        return Err(DwError::new("type alias chain is too deep"));
    }
    match value {
        TypeValue::Declared { inner, .. } => resolve_type_sub(inner, env, depth + 1, substitutions),
        TypeValue::Ref(name) => {
            if let Some(resolved) = substitutions.get(name) {
                return Ok(resolved.clone());
            }
            if let Some(declared) = declared_type(name, env) {
                resolve_type_sub(&declared, env, depth + 1, substitutions)
            } else if let Some(builtin) = crate::types::builtin(name) {
                Ok(builtin)
            } else {
                Err(DwError::new(format!("unknown type '{name}'")))
            }
        }
        TypeValue::Apply(name, arguments) => {
            let arguments = arguments
                .iter()
                .map(|argument| resolve_type_sub(argument, env, depth + 1, substitutions))
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(declared) = declared_type(name, env) {
                if let TypeValue::Declared { params, inner, .. } = &declared {
                    let mut local = substitutions.clone();
                    for (param, argument) in params.iter().zip(arguments.iter()) {
                        local.insert(param.clone(), argument.clone());
                    }
                    return resolve_type_sub(inner, env, depth + 1, &local);
                }
                resolve_type_sub(&declared, env, depth + 1, substitutions)
            } else if let Some(builtin) = crate::types::builtin(name) {
                Ok(builtin)
            } else {
                Err(DwError::new(format!("unknown type '{name}'")))
            }
        }
        TypeValue::Meta(inner, _) => resolve_type_sub(inner, env, depth + 1, substitutions),
        TypeValue::Array(item) => Ok(TypeValue::Array(Box::new(resolve_type_sub(
            item,
            env,
            depth + 1,
            substitutions,
        )?))),
        TypeValue::Union(items) => Ok(TypeValue::Union(
            items
                .iter()
                .map(|item| resolve_type_sub(item, env, depth + 1, substitutions))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        TypeValue::Intersection(items) => Ok(TypeValue::Intersection(
            items
                .iter()
                .map(|item| resolve_type_sub(item, env, depth + 1, substitutions))
                .collect::<Result<Vec<_>, _>>()?,
        )),
        TypeValue::Object(fields) => {
            let fields = fields
                .iter()
                .map(|field| {
                    let attributes = field
                        .attributes
                        .iter()
                        .map(|attribute| {
                            resolve_field_sub(attribute, env, depth + 1, substitutions)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(TypeField {
                        value: resolve_type_sub(&field.value, env, depth + 1, substitutions)?,
                        attributes,
                        ..field.clone()
                    })
                })
                .collect::<Result<Vec<_>, DwError>>()?;
            Ok(TypeValue::Object(fields))
        }
        other => Ok(other.clone()),
    }
}

/// Resolves a field type with generic substitutions.
fn resolve_field_sub(
    field: &TypeField,
    env: &Env,
    depth: usize,
    substitutions: &HashMap<String, TypeValue>,
) -> Result<TypeField, DwError> {
    let attributes = field
        .attributes
        .iter()
        .map(|attribute| resolve_field_sub(attribute, env, depth + 1, substitutions))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(TypeField {
        value: resolve_type_sub(&field.value, env, depth + 1, substitutions)?,
        attributes,
        ..field.clone()
    })
}

/// Returns whether an object entry satisfies a declared field.
fn field_matches(key: &str, field: &TypeField) -> bool {
    key == field.name
        || key
            .split_once('#')
            .map(|(_, local)| local == field.name)
            .unwrap_or(false)
}

/// Converts a value to a declared type.
fn cast_to_type(
    value: Value,
    type_value: &TypeValue,
    options: Option<&Value>,
    env: &Env,
) -> Result<Value, DwError> {
    let resolved = resolve_type(type_value, env, 0)?;
    cast_resolved(value, &resolved, options)
}

/// Converts a value to an already-resolved type.
fn cast_resolved(
    value: Value,
    type_value: &TypeValue,
    options: Option<&Value>,
) -> Result<Value, DwError> {
    match type_value {
        TypeValue::Any => Ok(value),
        TypeValue::Null => Ok(Value::Null),
        TypeValue::Array(_) => cast(value, "Array", options),
        TypeValue::Object(fields) => {
            let mut entries = match value {
                Value::Object(entries) => entries,
                other => {
                    return Err(DwError::new(format!(
                        "cannot convert {} to Object",
                        other.type_name()
                    )))
                }
            };
            for field in fields {
                match entries
                    .iter()
                    .position(|(key, _)| field_matches(key, field))
                {
                    Some(position) => {
                        let current = entries[position].1.clone();
                        entries[position].1 = cast_resolved(current, &field.value, options)?;
                    }
                    None if field.required => {
                        return Err(DwError::new(format!(
                            "missing required field '{}'",
                            field.name
                        )))
                    }
                    None => {}
                }
            }
            Ok(Value::Object(entries))
        }
        TypeValue::Union(items) => {
            for item in items {
                if is_resolved(&value, item) {
                    return Ok(value);
                }
            }
            let mut last_error = None;
            for item in items {
                match cast_resolved(value.clone(), item, options) {
                    Ok(casted) => return Ok(casted),
                    Err(error) => last_error = Some(error),
                }
            }
            Err(last_error.unwrap_or_else(|| DwError::new("cannot convert to union type")))
        }
        TypeValue::Intersection(items) => {
            let mut current = value;
            for item in items {
                current = cast_resolved(current, item, options)?;
            }
            Ok(current)
        }
        TypeValue::Meta(inner, _) | TypeValue::Declared { inner, .. } => {
            cast_resolved(value, inner, options)
        }
        TypeValue::Integer | TypeValue::Decimal => cast(value, "Number", options),
        TypeValue::Literal(literal) => {
            if value.unwrap_formatted() == literal {
                Ok(value)
            } else {
                Err(DwError::new(format!(
                    "expected literal {}",
                    literal.key_string()
                )))
            }
        }
        other => cast(value, &other.display(), options),
    }
}

/// Returns whether a value satisfies a declared type.
fn is_type_value(value: &Value, type_value: &TypeValue, env: &Env) -> Result<bool, DwError> {
    let resolved = resolve_type(type_value, env, 0)?;
    Ok(is_resolved(value, &resolved))
}

/// Returns whether a value structurally satisfies an already-resolved type.
fn is_resolved(value: &Value, type_value: &TypeValue) -> bool {
    match type_value {
        TypeValue::Any => true,
        TypeValue::Nothing => false,
        TypeValue::Null => matches!(value.unwrap_formatted(), Value::Null),
        TypeValue::Array(_) => matches!(value.unwrap_formatted(), Value::Array(_)),
        TypeValue::Object(fields) => match value.unwrap_formatted() {
            Value::Object(entries) => fields.iter().all(|field| {
                match entries
                    .iter()
                    .rev()
                    .find(|(key, _)| field_matches(key, field))
                {
                    Some((_, item)) => is_resolved(item, &field.value),
                    None => !field.required,
                }
            }),
            _ => false,
        },
        TypeValue::Union(items) => items.iter().any(|item| is_resolved(value, item)),
        TypeValue::Intersection(items) => items.iter().all(|item| is_resolved(value, item)),
        TypeValue::Meta(inner, _) | TypeValue::Declared { inner, .. } => is_resolved(value, inner),
        TypeValue::Integer | TypeValue::Decimal => is_type(value, "Number"),
        TypeValue::Literal(literal) => value.unwrap_formatted() == literal,
        other => is_type(value, &other.display()),
    }
}

fn option_text(options: Option<&Value>, key: &str) -> Option<String> {
    options
        .and_then(|value| value.get(key))
        .and_then(|value| match value {
            Value::String(text) => Some(text.clone()),
            _ => None,
        })
}

fn temporal_string(value: &Value, format: Option<&str>) -> String {
    // String casts deliberately ignore any format stored by an earlier parse.
    let value = value.unwrap_formatted();
    let pattern = format.unwrap_or("");
    match value {
        Value::String(text) => text.clone(),
        Value::Date(date) => {
            if pattern.is_empty() {
                crate::temporal::format_date(date)
            } else {
                crate::temporal::format_pattern(Some(date), None, None, pattern)
            }
        }
        Value::DateTime(date) => {
            if pattern.is_empty() {
                crate::temporal::format_date_time(date)
            } else {
                crate::temporal::format_pattern(
                    Some(&date.date),
                    Some(&date.time),
                    Some(&date.zone),
                    pattern,
                )
            }
        }
        Value::LocalDateTime(date) => {
            if pattern.is_empty() {
                crate::temporal::format_local_date_time(date)
            } else {
                crate::temporal::format_pattern(Some(&date.date), Some(&date.time), None, pattern)
            }
        }
        Value::LocalTime(time) => {
            if pattern.is_empty() {
                crate::temporal::format_local_time(time)
            } else {
                crate::temporal::format_pattern(None, Some(time), None, pattern)
            }
        }
        Value::Time(time) => {
            if pattern.is_empty() {
                crate::temporal::format_time(time)
            } else {
                crate::temporal::format_pattern(None, Some(&time.time), Some(&time.zone), pattern)
            }
        }
        Value::Period(period) => crate::temporal::format_period(period),
        Value::TimeZone(zone) => zone.label(),
        Value::Regex(pattern) => pattern.clone(),
        Value::Uri(text) | Value::Key(text) => text.clone(),
        other => crate::json::write(other),
    }
}

fn pattern_from(options: Option<&Value>) -> Option<String> {
    option_text(options, "format").or_else(|| option_text(options, "unit"))
}

fn formatted_display(input: &Value, result: &Value, format: Option<&str>) -> Option<String> {
    let pattern = format.filter(|pattern| !pattern.is_empty())?;
    let month_names = has_month_name_pattern(pattern);
    match input {
        // Parsing a string keeps the original text unless a month name needs canonical case.
        Value::String(text)
            if !(month_names && matches!(result.unwrap_formatted(), Value::Date(_))) =>
        {
            Some(text.clone())
        }
        // Reformatting an existing temporal value applies the requested pattern.
        _ => Some(temporal_string(result, Some(pattern))),
    }
}

/// Reports whether a date pattern contains a month-name field.
fn has_month_name_pattern(pattern: &str) -> bool {
    let chars: Vec<char> = pattern.chars().collect();
    let mut index = 0usize;
    while index < chars.len() {
        let c = chars[index];
        if c == '\'' {
            index += 1;
            while index < chars.len() && chars[index] != '\'' {
                index += 1;
            }
            index += 1;
            continue;
        }
        if c == 'M' || c == 'L' {
            let start = index;
            while index < chars.len() && chars[index] == c {
                index += 1;
            }
            if index - start >= 3 {
                return true;
            }
            continue;
        }
        index += 1;
    }
    false
}

fn parse_date_value(value: &Value, format: Option<&str>) -> Result<Value, DwError> {
    let value = value.unwrap_formatted();
    let date = match value {
        Value::Date(date) => *date,
        Value::DateTime(date) => date.date,
        Value::LocalDateTime(date) => date.date,
        Value::String(text) => {
            let parsed = match format {
                Some(pattern) if !pattern.is_empty() => {
                    crate::temporal::parse_date_pattern(text, pattern)
                }
                _ => crate::temporal::parse_date(text)
                    .or_else(|| crate::temporal::parse_date_pattern(text, "uuuu/MM/dd")),
            };
            parsed.ok_or_else(|| DwError::new(format!("cannot convert '{text}' to Date")))?
        }
        other => {
            return Err(DwError::new(format!(
                "cannot convert {} to Date",
                other.type_name()
            )))
        }
    };
    let result = Value::Date(date);
    let display = formatted_display(value, &result, format);
    Ok(result.apply_format(display.as_deref()))
}

fn parse_date_time_value(value: &Value, format: Option<&str>) -> Result<Value, DwError> {
    let value = value.unwrap_formatted();
    let date_time = match value {
        Value::DateTime(date) => date.clone(),
        Value::LocalDateTime(date) => crate::temporal::DateTime {
            date: date.date,
            time: date.time,
            zone: crate::temporal::Zone::utc(),
        },
        Value::String(text) => {
            if let Some(pattern) = format.filter(|pattern| !pattern.is_empty()) {
                crate::temporal::parse_date_time_pattern(text, pattern)
                    .ok_or_else(|| DwError::new(format!("cannot convert '{text}' to DateTime")))?
            } else {
                match crate::temporal::parse_literal(text) {
                    Some(Value::DateTime(value)) => value,
                    _ => crate::temporal::parse_date_time_pattern(text, "uuuu-MM-dd'T'HH:mm:ssXXX")
                        .or_else(|| {
                            crate::temporal::parse_date_time_pattern(text, "uuuu-MM-dd HH:mm:ssXXX")
                        })
                        .ok_or_else(|| {
                            DwError::new(format!("cannot convert '{text}' to DateTime"))
                        })?,
                }
            }
        }
        other => {
            return Err(DwError::new(format!(
                "cannot convert {} to DateTime",
                other.type_name()
            )))
        }
    };
    let result = Value::DateTime(date_time);
    let display = formatted_display(value, &result, format);
    Ok(result.apply_format(display.as_deref()))
}

fn parse_local_date_time_value(value: &Value, format: Option<&str>) -> Result<Value, DwError> {
    let value = value.unwrap_formatted();
    let date_time = match value {
        Value::LocalDateTime(date) => date.clone(),
        Value::DateTime(date) => crate::temporal::LocalDateTime {
            date: date.date,
            time: date.time,
        },
        Value::String(text) => {
            if let Some(pattern) = format.filter(|pattern| !pattern.is_empty()) {
                crate::temporal::parse_local_date_time_pattern(text, pattern).ok_or_else(|| {
                    DwError::new(format!("cannot convert '{text}' to LocalDateTime"))
                })?
            } else {
                match crate::temporal::parse_literal(text) {
                    Some(Value::LocalDateTime(value)) => value,
                    _ => crate::temporal::parse_local_date_time_pattern(
                        text,
                        "uuuu-MM-dd'T'HH:mm:ss",
                    )
                    .or_else(|| {
                        crate::temporal::parse_local_date_time_pattern(text, "uuuu-MM-dd HH:mm:ss")
                    })
                    .ok_or_else(|| {
                        DwError::new(format!("cannot convert '{text}' to LocalDateTime"))
                    })?,
                }
            }
        }
        other => {
            return Err(DwError::new(format!(
                "cannot convert {} to LocalDateTime",
                other.type_name()
            )))
        }
    };
    let result = Value::LocalDateTime(date_time);
    let display = formatted_display(value, &result, format);
    Ok(result.apply_format(display.as_deref()))
}

fn parse_local_time_value(value: &Value, format: Option<&str>) -> Result<Value, DwError> {
    let value = value.unwrap_formatted();
    let time = match value {
        Value::LocalTime(time) => *time,
        Value::Time(time) => time.time,
        Value::String(text) => {
            if let Some(pattern) = format.filter(|pattern| !pattern.is_empty()) {
                crate::temporal::parse_local_time_pattern(text, pattern)
                    .ok_or_else(|| DwError::new(format!("cannot convert '{text}' to LocalTime")))?
            } else {
                match crate::temporal::parse_literal(text) {
                    Some(Value::LocalTime(value)) => value,
                    _ => crate::temporal::parse_local_time_pattern(text, "HH:mm:ss")
                        .or_else(|| crate::temporal::parse_local_time_pattern(text, "HH:mm"))
                        .ok_or_else(|| {
                            DwError::new(format!("cannot convert '{text}' to LocalTime"))
                        })?,
                }
            }
        }
        other => {
            return Err(DwError::new(format!(
                "cannot convert {} to LocalTime",
                other.type_name()
            )))
        }
    };
    let result = Value::LocalTime(time);
    let display = formatted_display(value, &result, format);
    Ok(result.apply_format(display.as_deref()))
}

fn parse_time_value(value: &Value, format: Option<&str>) -> Result<Value, DwError> {
    let value = value.unwrap_formatted();
    let time = match value {
        Value::Time(time) => time.clone(),
        Value::LocalTime(time) => crate::temporal::Time {
            time: *time,
            zone: crate::temporal::Zone::utc(),
        },
        Value::String(text) => {
            if let Some(pattern) = format.filter(|pattern| !pattern.is_empty()) {
                crate::temporal::parse_time_pattern(text, pattern)
                    .ok_or_else(|| DwError::new(format!("cannot convert '{text}' to Time")))?
            } else {
                match crate::temporal::parse_literal(text) {
                    Some(Value::Time(value)) => value,
                    _ => crate::temporal::parse_time_pattern(text, "HH:mm:ssXXX")
                        .or_else(|| crate::temporal::parse_time_pattern(text, "HH:mm:ss"))
                        .ok_or_else(|| DwError::new(format!("cannot convert '{text}' to Time")))?,
                }
            }
        }
        other => {
            return Err(DwError::new(format!(
                "cannot convert {} to Time",
                other.type_name()
            )))
        }
    };
    let result = Value::Time(time);
    let display = formatted_display(value, &result, format);
    Ok(result.apply_format(display.as_deref()))
}

fn period_to_number(
    period: &crate::temporal::Period,
    unit: Option<&str>,
) -> Result<Number, DwError> {
    let unit = unit.unwrap_or(if period.date_based {
        "months"
    } else {
        "seconds"
    });
    let years = Number::from_i64(period.years);
    let months = Number::from_i64(period.months);
    let days = Number::from_i64(period.days);
    match unit {
        "years" => {
            let months_part = months
                .div(&Number::from_i64(12))
                .unwrap_or_else(Number::zero);
            Ok(years.add(&months_part))
        }
        "months" => Ok(years.mul(&Number::from_i64(12)).add(&months)),
        "days" => Ok(years
            .mul(&Number::from_i64(365))
            .add(&months.mul(&Number::from_i64(30)))
            .add(&days)),
        "nanos" => Ok(period.time_seconds.mul(&Number::from_i64(1_000_000_000))),
        "milliseconds" | "millis" => Ok(period.time_seconds.mul(&Number::from_i64(1_000))),
        "seconds" => Ok(period.time_seconds.clone()),
        "minutes" => Ok(period
            .time_seconds
            .div(&Number::from_i64(60))
            .unwrap_or_else(Number::zero)),
        "hours" => Ok(period
            .time_seconds
            .div(&Number::from_i64(3_600))
            .unwrap_or_else(Number::zero)),
        other => Err(DwError::new(format!("unsupported period unit '{other}'"))),
    }
}

/// Converts a value to a named type with optional cast options.
pub fn cast_value(
    value: Value,
    type_name: &str,
    options: Option<&Value>,
) -> Result<Value, DwError> {
    cast(value, type_name, options)
}

/// Converts a value with `as`, supporting scalar, collection, temporal, and binary types.
fn cast(value: Value, type_name: &str, options: Option<&Value>) -> Result<Value, DwError> {
    // Conversions inspect the ISO value; only the target temporal type keeps a new format.
    let value = value.unwrap_formatted().clone();
    let base = type_name.split('{').next().unwrap_or(type_name).trim();
    let format = pattern_from(options);
    match base {
        "Any" => Ok(value),
        "String" => match value {
            Value::Binary(bytes) => String::from_utf8(bytes)
                .map(Value::String)
                .map_err(|_| DwError::new("binary content is not valid UTF-8")),
            other => Ok(Value::String(temporal_string(&other, format.as_deref()))),
        },
        "Number" => match value {
            Value::Number(_) => Ok(value),
            Value::String(text) => Number::parse(&text)
                .map(Value::Number)
                .ok_or_else(|| DwError::new("cannot convert string to number")),
            Value::Bool(value) => Ok(Value::Number(Number::from_i64(if value { 1 } else { 0 }))),
            Value::DateTime(date) => {
                let millis = matches!(format.as_deref(), Some("milliseconds" | "millis"));
                crate::temporal::timestamp_seconds(&date).map(|seconds| {
                    Value::Number(Number::from_i64(if millis {
                        seconds * 1000
                    } else {
                        seconds
                    }))
                })
            }
            Value::Period(period) => {
                period_to_number(&period, format.as_deref()).map(Value::Number)
            }
            other => Err(DwError::new(format!(
                "cannot convert {} to number",
                other.type_name()
            ))),
        },
        "Boolean" => match value {
            Value::Bool(_) => Ok(value),
            Value::String(text) if text.eq_ignore_ascii_case("true") => Ok(Value::Bool(true)),
            Value::String(text) if text.eq_ignore_ascii_case("false") => Ok(Value::Bool(false)),
            other => Err(DwError::new(format!(
                "cannot convert {} to boolean",
                other.type_name()
            ))),
        },
        "Array" => match value {
            Value::Array(_) => Ok(value),
            Value::Null => Ok(Value::Array(Vec::new())),
            other => Ok(Value::Array(vec![other])),
        },
        "Object" => match value {
            Value::Object(_) => Ok(value),
            other => Err(DwError::new(format!(
                "cannot convert {} to object",
                other.type_name()
            ))),
        },
        "Null" => Ok(Value::Null),
        "Date" => parse_date_value(&value, format.as_deref()),
        "DateTime" => match value {
            Value::Number(number) => {
                let millis = matches!(format.as_deref(), Some("milliseconds" | "millis"));
                let value = number
                    .to_i64()
                    .ok_or_else(|| DwError::new("expected an integer timestamp"))?;
                crate::temporal::utc_date_time_from_timestamp(value, millis).map(Value::DateTime)
            }
            other => parse_date_time_value(&other, format.as_deref()),
        },
        "LocalDateTime" => parse_local_date_time_value(&value, format.as_deref()),
        "LocalTime" => parse_local_time_value(&value, format.as_deref()),
        "Time" => parse_time_value(&value, format.as_deref()),
        "TimeZone" => match value {
            Value::TimeZone(_) => Ok(value),
            Value::String(text) => crate::temporal::Zone::parse(&text)
                .map(Value::TimeZone)
                .ok_or_else(|| DwError::new(format!("cannot convert '{text}' to TimeZone"))),
            other => Err(DwError::new(format!(
                "cannot convert {} to TimeZone",
                other.type_name()
            ))),
        },
        "Period" => match value {
            Value::Period(_) => Ok(value),
            Value::String(text) => crate::temporal::parse_period(&text)
                .map(Value::Period)
                .ok_or_else(|| DwError::new(format!("cannot convert '{text}' to Period"))),
            other => Err(DwError::new(format!(
                "cannot convert {} to Period",
                other.type_name()
            ))),
        },
        "Binary" => match value {
            Value::Binary(_) => Ok(value),
            Value::Number(number) => Ok(Value::Binary(crate::crypto::bytes(
                &Value::Number(number),
                "binary cast",
            )?)),
            Value::String(text) => {
                let base = option_text(options, "base").unwrap_or_default();
                let bytes = match base.as_str() {
                    "16" | "hex" => crate::temporal::hex_decode(&text)?,
                    "64" | "base64" => crate::temporal::base64_decode(&text)?,
                    _ => text.into_bytes(),
                };
                Ok(Value::Binary(bytes))
            }
            other => Err(DwError::new(format!(
                "cannot convert {} to Binary",
                other.type_name()
            ))),
        },
        "Regex" => match value {
            Value::Regex(_) => Ok(value),
            Value::String(text) => Ok(Value::Regex(text)),
            other => Err(DwError::new(format!(
                "cannot convert {} to Regex",
                other.type_name()
            ))),
        },
        "Uri" | "URI" => match value {
            Value::Uri(_) => Ok(value),
            Value::String(text) => Ok(Value::Uri(text)),
            other => Ok(Value::Uri(other.key_string())),
        },
        "Key" => Ok(Value::Key(value.key_string())),
        other => Err(DwError::new(format!("unsupported type '{other}'"))),
    }
}
