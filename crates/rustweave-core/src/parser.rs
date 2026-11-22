// SPDX-License-Identifier: MIT OR Apache-2.0
//! Recursive-descent parser for scripts and expressions.

use crate::ast::{BinOp, Expr, InterpSegment, MatchPattern, Param, TypeParamDef, UnOp};
use crate::error::DwError;
use crate::lexer::{lex, InterpPart, Token};
use crate::number::Number;
use crate::value::Value;

/// A named function declared in a script header.
#[derive(Clone, Debug)]
pub struct FunDef {
    pub name: String,
    pub params: Vec<Param>,
    pub type_params: Vec<TypeParamDef>,
    pub body: Expr,
}

/// A declaration from a script header.
#[derive(Clone, Debug)]
pub enum HeaderItem {
    /// A global `var` binding.
    Var(String, Expr),
    /// A global `fun` definition.
    Fun(FunDef),
    /// A named type declaration with its type parameters and source expression.
    Type(String, Vec<String>, String),
    /// An annotation definition with its metadata key.
    Annotation(String, String),
}

/// A parsed script: header declarations followed by a body expression.
#[derive(Clone, Debug)]
pub struct Script {
    pub items: Vec<HeaderItem>,
    pub imports: Vec<String>,
    pub import_aliases: Vec<(String, String)>,
    pub output: Option<String>,
    pub output_writer: Option<String>,
    pub output_options: Option<Value>,
    pub namespaces: Vec<(String, String)>,
    pub body: Expr,
}

/// Adds a namespace declaration, rejecting a repeated prefix.
fn add_namespace(
    namespaces: &mut Vec<(String, String)>,
    prefix: &str,
    uri: &str,
) -> Result<(), DwError> {
    if namespaces.iter().any(|(existing, _)| existing == prefix) {
        return Err(DwError::new(format!(
            "duplicate namespace prefix '{prefix}'"
        )));
    }
    namespaces.push((prefix.to_string(), uri.to_string()));
    Ok(())
}

/// Reports whether a character can appear in an identifier.
fn is_ident_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Removes `ns prefix uri` declarations from a body and returns them.
///
/// Namespace declarations are metadata for the output writers, so the
/// expression parser does not need to see them.
fn extract_do_namespaces(text: &str) -> Result<(String, Vec<(String, String)>), DwError> {
    let chars: Vec<char> = text.chars().collect();
    let mut namespaces = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut index = 0usize;
    while index < chars.len() {
        let character = chars[index];
        if character == '"' || character == '\'' {
            let quote = character;
            out.push(character);
            index += 1;
            while index < chars.len() {
                let current = chars[index];
                out.push(current);
                index += 1;
                if current == '\\' {
                    if let Some(escaped) = chars.get(index) {
                        out.push(*escaped);
                        index += 1;
                    }
                } else if current == quote {
                    break;
                }
            }
            continue;
        }
        let starts_ident =
            is_ident_char(character) && (index == 0 || !is_ident_char(chars[index - 1]));
        if starts_ident
            && character == 'n'
            && chars.get(index + 1) == Some(&'s')
            && chars
                .get(index + 2)
                .map(|next| !is_ident_char(*next))
                .unwrap_or(false)
            && chars
                .get(index + 2)
                .map(|next| next.is_whitespace())
                .unwrap_or(false)
        {
            let mut cursor = index + 2;
            while cursor < chars.len() && chars[cursor].is_whitespace() {
                cursor += 1;
            }
            let prefix_start = cursor;
            while cursor < chars.len() && is_ident_char(chars[cursor]) {
                cursor += 1;
            }
            let prefix: String = chars[prefix_start..cursor].iter().collect();
            if !prefix.is_empty() && cursor < chars.len() && chars[cursor].is_whitespace() {
                while cursor < chars.len() && chars[cursor].is_whitespace() {
                    cursor += 1;
                }
                let uri_start = cursor;
                while cursor < chars.len()
                    && !chars[cursor].is_whitespace()
                    && chars[cursor] != '{'
                    && chars[cursor] != '}'
                {
                    if chars[cursor] == '-'
                        && chars.get(cursor + 1) == Some(&'-')
                        && chars.get(cursor + 2) == Some(&'-')
                    {
                        break;
                    }
                    cursor += 1;
                }
                let uri: String = chars[uri_start..cursor].iter().collect();
                if !uri.is_empty() {
                    add_namespace(&mut namespaces, &prefix, &uri)?;
                    out.push_str(&format!("var __namespace_{} = null", namespaces.len()));
                    index = cursor;
                    continue;
                }
            }
        }
        out.push(character);
        index += 1;
    }
    Ok((out, namespaces))
}

/// Removes line and block comments while keeping line boundaries.
fn strip_comments(lines: &[&str]) -> Vec<String> {
    let mut in_block = false;
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let chars: Vec<char> = line.chars().collect();
        let mut cleaned = String::new();
        let mut index = 0usize;
        while index < chars.len() {
            if in_block {
                if chars[index] == '*' && chars.get(index + 1) == Some(&'/') {
                    in_block = false;
                    index += 2;
                } else {
                    index += 1;
                }
                continue;
            }
            if chars[index] == '/' && chars.get(index + 1) == Some(&'/') {
                if index > 0 && chars[index - 1] == ':' {
                    cleaned.push_str("//");
                    index += 2;
                    continue;
                }
                break;
            }
            if chars[index] == '/' && chars.get(index + 1) == Some(&'*') {
                in_block = true;
                index += 2;
                continue;
            }
            cleaned.push(chars[index]);
            index += 1;
        }
        out.push(cleaned);
    }
    out
}

/// Finds the header separator, ignoring `---` used inside a body or `do` block.
fn find_header_separator(lines: &[String]) -> Option<usize> {
    for (index, line) in lines.iter().enumerate() {
        if line.trim() != "---" {
            continue;
        }
        let is_header = lines[..index].iter().all(|line| {
            let line = line.trim();
            line.is_empty()
                || line.starts_with("%dw")
                || line.starts_with("output ")
                || line.starts_with("import ")
                || line.starts_with("var ")
                || line.starts_with("fun ")
                || line.starts_with("type ")
                || line.starts_with("ns ")
                || line.starts_with("annotation ")
                || line.starts_with('@')
        });
        if is_header {
            return Some(index);
        }
    }
    None
}

/// Splits a possibly generic declaration name into its base and parameters.
fn split_generic_name(text: &str) -> Result<(String, Vec<String>), DwError> {
    let text = text.trim();
    match text.split_once('<') {
        Some((base, rest)) => {
            let inner = rest
                .strip_suffix('>')
                .ok_or_else(|| DwError::new("unterminated type parameters"))?;
            let params = inner
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect();
            Ok((base.trim().to_string(), params))
        }
        None => Ok((text.to_string(), Vec::new())),
    }
}

/// Extracts the metadata key from a `@Metadata(key="...")` line.
fn metadata_key(text: &str) -> Result<String, DwError> {
    let rest = text
        .strip_prefix("@Metadata(")
        .and_then(|rest| rest.strip_suffix(')'))
        .ok_or_else(|| DwError::new("invalid metadata annotation"))?;
    let (name, value) = rest
        .split_once('=')
        .ok_or_else(|| DwError::new("metadata annotation requires a key"))?;
    if name.trim() != "key" {
        return Err(DwError::new(
            "metadata annotation requires a 'key' argument",
        ));
    }
    Ok(value.trim().trim_matches(['"', '\'']).to_string())
}

/// Parses a complete script with an optional header.
pub fn parse_script(text: &str) -> Result<Script, DwError> {
    let lines: Vec<&str> = text.lines().collect();
    let cleaned = strip_comments(&lines);
    let separator = find_header_separator(&cleaned);
    let (header_lines, body_text) = match separator {
        Some(index) => (&cleaned[..index], lines[index + 1..].join("\n")),
        None => (&cleaned[..0], text.to_string()),
    };

    let mut items = Vec::new();
    let mut imports = Vec::new();
    let mut import_aliases = Vec::new();
    let mut output = None;
    let mut output_writer = None;
    let mut output_options = None;
    let mut namespaces = Vec::new();
    let mut pending_metadata: Option<String> = None;
    for line in header_lines {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("output ") {
            let (mime, writer, options) = parse_output_declaration(rest)?;
            output = Some(mime);
            output_writer = writer;
            output_options = options;
            continue;
        }
        if line.starts_with("import ") {
            let rest = line.trim_start_matches("import ").trim();
            if let Some((names, module)) = rest.split_once(" from ") {
                imports.push(module.trim().to_string());
                for item in names.split(',') {
                    let item = item.trim();
                    if item.is_empty() || item == "*" {
                        continue;
                    }
                    if let Some((original, alias)) = item.split_once(" as ") {
                        import_aliases
                            .push((alias.trim().to_string(), original.trim().to_string()));
                    }
                }
            }
            continue;
        }
        if line.is_empty() || line.starts_with("%dw") {
            continue;
        }
        if line.starts_with('@') {
            pending_metadata = Some(metadata_key(line)?);
            continue;
        }
        if let Some(rest) = line.strip_prefix("annotation ") {
            let open = rest
                .find('(')
                .ok_or_else(|| DwError::new("invalid annotation declaration"))?;
            let close = rest
                .rfind(')')
                .ok_or_else(|| DwError::new("invalid annotation declaration"))?;
            let name = rest[..open].trim().to_string();
            if name.is_empty() {
                return Err(DwError::new("invalid annotation declaration"));
            }
            let params: Vec<&str> = rest[open + 1..close]
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect();
            if params.len() != 1 {
                return Err(DwError::new(
                    "a metadata annotation requires exactly one parameter",
                ));
            }
            let (param_name, _) = params[0]
                .split_once(':')
                .ok_or_else(|| DwError::new("annotation parameter requires a type"))?;
            if param_name.trim() != "value" {
                return Err(DwError::new(
                    "a metadata annotation parameter must be named 'value'",
                ));
            }
            let key = pending_metadata
                .take()
                .ok_or_else(|| DwError::new("annotation is missing @Metadata"))?;
            items.push(HeaderItem::Annotation(name, key));
            continue;
        }
        if let Some(rest) = line.strip_prefix("var ") {
            let (name, value) = split_assignment(rest)?;
            let name = name.split(':').next().unwrap_or(name).trim().to_string();
            if name.is_empty() {
                return Err(DwError::new("invalid var declaration"));
            }
            if is_reserved(&name) {
                return Err(DwError::new(format!(
                    "reserved word '{name}' cannot be a variable name"
                )));
            }
            items.push(HeaderItem::Var(name, parse_expression(value.trim())?));
            continue;
        }
        if let Some(rest) = line.strip_prefix("fun ") {
            items.push(HeaderItem::Fun(parse_fun(rest.trim())?));
            continue;
        }
        if let Some(rest) = line.strip_prefix("type ") {
            let (declared, value) = rest
                .split_once('=')
                .ok_or_else(|| DwError::new("invalid type declaration"))?;
            let (name, params) = split_generic_name(declared)?;
            if name.is_empty() {
                return Err(DwError::new("invalid type declaration"));
            }
            items.push(HeaderItem::Type(name, params, value.trim().to_string()));
            continue;
        }
        if let Some(rest) = line.strip_prefix("ns ") {
            let mut parts = rest.split_whitespace();
            let prefix = parts
                .next()
                .ok_or_else(|| DwError::new("namespace declaration is missing a prefix"))?;
            let uri = parts
                .next()
                .ok_or_else(|| DwError::new("namespace declaration is missing a URI"))?;
            if parts.next().is_some() {
                return Err(DwError::new("invalid namespace declaration"));
            }
            add_namespace(&mut namespaces, prefix, uri)?;
            continue;
        }
        return Err(DwError::new(format!("unsupported header line: {line}")));
    }

    let (body_text, body_namespaces) = extract_do_namespaces(&body_text)?;
    for (prefix, uri) in body_namespaces {
        add_namespace(&mut namespaces, &prefix, &uri)?;
    }
    let body = parse_expression(&body_text)?;
    Ok(Script {
        items,
        imports,
        import_aliases,
        output,
        output_writer,
        output_options,
        namespaces,
        body,
    })
}

fn parse_output_declaration(
    text: &str,
) -> Result<(String, Option<String>, Option<Value>), DwError> {
    let mut chars = text.trim().char_indices().peekable();
    let mut mime = String::new();
    while let Some((_, character)) = chars.peek().copied() {
        if character.is_whitespace() || character == ',' {
            break;
        }
        mime.push(character);
        chars.next();
    }
    if mime.is_empty() {
        return Err(DwError::new("output declaration is missing a MIME type"));
    }

    let mut rest = chars
        .peek()
        .map(|(index, _)| text[*index..].trim().to_string())
        .unwrap_or_default();
    if rest.is_empty() {
        return Ok((mime, None, None));
    }

    let mut writer = None;
    if let Some(after) = rest.strip_prefix("with") {
        if after.starts_with(char::is_whitespace) || after.is_empty() {
            let after = after.trim_start();
            if after.is_empty() {
                return Err(DwError::new("output writer is missing"));
            }
            let end = after
                .find(|character: char| character.is_whitespace() || character == ',')
                .unwrap_or(after.len());
            writer = Some(after[..end].to_string());
            rest = after[end..].trim().to_string();
        }
    }
    if rest.is_empty() {
        return Ok((mime, writer, None));
    }

    let mut entries = Vec::new();
    let mut cursor = 0usize;
    while cursor < rest.len() {
        while cursor < rest.len() {
            let character = rest[cursor..].chars().next().unwrap_or(' ');
            if character.is_whitespace() || character == ',' {
                cursor += character.len_utf8();
            } else {
                break;
            }
        }
        if cursor >= rest.len() {
            break;
        }
        let key_start = cursor;
        while cursor < rest.len() {
            let character = rest[cursor..].chars().next().unwrap_or(' ');
            if character == '=' || character.is_whitespace() || character == ',' {
                break;
            }
            cursor += character.len_utf8();
        }
        let key = rest[key_start..cursor].trim();
        if key.is_empty() {
            return Err(DwError::new("invalid output property"));
        }
        while cursor < rest.len() {
            let character = rest[cursor..].chars().next().unwrap_or(' ');
            if character.is_whitespace() {
                cursor += character.len_utf8();
            } else {
                break;
            }
        }
        if !rest[cursor..].starts_with('=') {
            return Err(DwError::new(format!(
                "output property '{key}' is missing a value"
            )));
        }
        cursor += 1;
        while cursor < rest.len() {
            let character = rest[cursor..].chars().next().unwrap_or(' ');
            if character.is_whitespace() {
                cursor += character.len_utf8();
            } else {
                break;
            }
        }
        let value = if rest[cursor..].starts_with('"') || rest[cursor..].starts_with('\'') {
            let quote = rest[cursor..].chars().next().unwrap_or('"');
            cursor += quote.len_utf8();
            let mut text = String::new();
            let mut escaped = false;
            while cursor < rest.len() {
                let character = rest[cursor..].chars().next().unwrap_or(' ');
                cursor += character.len_utf8();
                if escaped {
                    text.push(character);
                    escaped = false;
                } else if character == '\\' {
                    escaped = true;
                } else if character == quote {
                    break;
                } else {
                    text.push(character);
                }
            }
            Value::String(text)
        } else {
            let value_start = cursor;
            while cursor < rest.len() {
                let character = rest[cursor..].chars().next().unwrap_or(' ');
                if character.is_whitespace() || character == ',' {
                    break;
                }
                cursor += character.len_utf8();
            }
            let token = &rest[value_start..cursor];
            match token {
                "true" => Value::Bool(true),
                "false" => Value::Bool(false),
                "null" => Value::Null,
                other => match Number::parse(other) {
                    Some(number) => Value::Number(number),
                    None => Value::String(other.to_string()),
                },
            }
        };
        entries.push((key.to_string(), value));
    }
    Ok((mime, writer, Some(Value::Object(entries))))
}

/// Splits `name = value` without splitting comparison operators.
fn split_assignment(text: &str) -> Result<(&str, &str), DwError> {
    let bytes = text.as_bytes();
    for (index, c) in text.char_indices() {
        if c != '=' {
            continue;
        }
        let prev = if index > 0 { bytes[index - 1] } else { 0 };
        let next = bytes.get(index + 1).copied().unwrap_or(0);
        if next == b'=' || prev == b'=' || prev == b'<' || prev == b'>' || prev == b'!' {
            continue;
        }
        return Ok((&text[..index], &text[index + 1..]));
    }
    Err(DwError::new("expected '=' in declaration"))
}

/// Parses a `fun name<T>(params) = body` header line.
fn parse_fun(text: &str) -> Result<FunDef, DwError> {
    let open = text
        .find('(')
        .ok_or_else(|| DwError::new("invalid function declaration"))?;
    let name_text = text[..open].trim();
    if name_text.is_empty() {
        return Err(DwError::new("invalid function declaration"));
    }
    let (name, type_params) = parse_type_params(name_text)?;
    if name.is_empty() {
        return Err(DwError::new("invalid function declaration"));
    }
    let close = text
        .find(')')
        .ok_or_else(|| DwError::new("invalid function declaration"))?;
    let param_text = &text[open + 1..close];
    let mut params = Vec::new();
    for part in param_text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        params.push(parse_param(part)?);
    }
    validate_defaults(&params)?;
    let rest = text[close + 1..].trim();
    let rest = match rest.strip_prefix(':') {
        Some(after) => {
            let end = after
                .find('=')
                .ok_or_else(|| DwError::new("invalid function declaration"))?;
            &after[end..]
        }
        None => rest,
    };
    let equals = rest
        .find('=')
        .ok_or_else(|| DwError::new("invalid function declaration"))?;
    let body = parse_expression(rest[equals + 1..].trim())?;
    Ok(FunDef {
        name,
        params,
        type_params,
        body,
    })
}

/// Parses `<T, U>` type parameters appended to a declaration name.
fn parse_type_params(text: &str) -> Result<(String, Vec<TypeParamDef>), DwError> {
    match text.split_once('<') {
        Some((name, rest)) => {
            let inner = rest
                .strip_suffix('>')
                .ok_or_else(|| DwError::new("unterminated type parameters"))?;
            let mut params = Vec::new();
            for part in inner
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                let (param_name, bound) = match part.split_once("<:") {
                    Some((param_name, bound)) => {
                        (param_name.trim(), Some(bound.trim().to_string()))
                    }
                    None => (part, None),
                };
                params.push(TypeParamDef {
                    name: param_name.to_string(),
                    bound,
                });
            }
            Ok((name.trim().to_string(), params))
        }
        None => Ok((text.trim().to_string(), Vec::new())),
    }
}

/// Rejects default values that are neither a leading nor a trailing group.
fn validate_defaults(params: &[Param]) -> Result<(), DwError> {
    let mut saw_default = false;
    let mut saw_required_after_default = false;
    for param in params {
        if param.default.is_some() {
            if saw_required_after_default {
                return Err(DwError::new(
                    "default parameters must form a leading or trailing group",
                ));
            }
            saw_default = true;
        } else if saw_default {
            saw_required_after_default = true;
        }
    }
    Ok(())
}

/// Parses one parameter with an optional type and default value.
fn parse_param(text: &str) -> Result<Param, DwError> {
    let (left, default) = match text.split_once('=') {
        Some((left, right)) => (left.trim(), Some(parse_expression(right.trim())?)),
        None => (text.trim(), None),
    };
    let (name, type_name) = match left.split_once(':') {
        Some((name, type_name)) => (name.trim(), Some(type_name.trim().to_string())),
        None => (left, None),
    };
    Ok(Param {
        name: name.to_string(),
        default,
        type_name,
    })
}

/// Parses one expression from source text.
pub fn parse_expression(text: &str) -> Result<Expr, DwError> {
    let tokens = lex(text)?;
    parse_tokens(&tokens)
}

/// Parses an expression from an existing token slice, requiring a complete parse.
fn parse_tokens(tokens: &[Token]) -> Result<Expr, DwError> {
    let mut tokens = tokens.to_vec();
    if !matches!(tokens.last(), Some(Token::Eof)) {
        tokens.push(Token::Eof);
    }
    let mut parser = Parser { tokens, pos: 0 };
    let expr = parser.parse_expr(0)?;
    if !matches!(parser.peek(), Token::Eof) {
        return Err(parser.error("unexpected token"));
    }
    Ok(expr)
}

/// Token cursor used while parsing.
struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    /// Returns the current token without consuming it.
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&Token::Eof)
    }

    /// Consumes and returns the current token.
    fn advance(&mut self) -> Token {
        let token = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        token
    }

    /// Builds an error that includes the current token.
    fn error(&self, message: &str) -> DwError {
        DwError::new(format!("{message} near {:?}", self.peek()))
    }

    /// Consumes `expected`, or returns an error.
    fn expect(&mut self, expected: Token) -> Result<(), DwError> {
        if self.peek() == &expected {
            self.advance();
            Ok(())
        } else {
            Err(self.error("unexpected token"))
        }
    }

    /// Returns the current token as an identifier, if it is one.
    fn ident(&self) -> Option<&str> {
        match self.peek() {
            Token::Ident(name) => Some(name),
            _ => None,
        }
    }

    /// Consumes a field name, accepting an identifier or a quoted string.
    fn key_name(&mut self) -> Result<String, DwError> {
        match self.advance() {
            Token::Ident(name) => Ok(name),
            Token::Str(text) => Ok(text),
            other => Err(DwError::new(format!(
                "expected field name, found {other:?}"
            ))),
        }
    }

    /// Parses the attribute name after `.@`, if one is present.
    fn parse_attribute(&mut self, target: Expr) -> Expr {
        match self.peek().clone() {
            Token::Ident(name) => {
                self.advance();
                Expr::AttrSelect(Box::new(target), Some(name))
            }
            Token::Str(text) => {
                self.advance();
                Expr::AttrSelect(Box::new(target), Some(text))
            }
            _ => Expr::AttrSelect(Box::new(target), None),
        }
    }

    /// Parses an expression using precedence climbing with the given minimum binding power.
    fn parse_expr(&mut self, min_bp: u8) -> Result<Expr, DwError> {
        let mut left = self.parse_prefix()?;
        loop {
            match self.peek().clone() {
                Token::Dot => {
                    self.advance();
                    if matches!(self.peek(), Token::Op(op) if op == "^") {
                        self.advance();
                        left = match self.peek().clone() {
                            Token::Ident(name) => {
                                self.advance();
                                Expr::MetaKey(Box::new(left), name)
                            }
                            Token::Str(text) => {
                                self.advance();
                                Expr::MetaKey(Box::new(left), text)
                            }
                            _ => Expr::MetaAll(Box::new(left)),
                        };
                        continue;
                    }
                    match self.peek().clone() {
                        Token::At => {
                            self.advance();
                            left = self.parse_attribute(left);
                        }
                        Token::Op(op) if op == "*" => {
                            self.advance();
                            let name = self.key_name()?;
                            left = Expr::MultiSelect(Box::new(left), name);
                        }
                        Token::Op(op) if op == "&" => {
                            self.advance();
                            let name = self.key_name()?;
                            left = Expr::KeyValueSelect(Box::new(left), name);
                        }
                        _ => {
                            let name = self.key_name()?;
                            left = Expr::Select(Box::new(left), name);
                        }
                    }
                }
                Token::DotDot => {
                    self.advance();
                    if matches!(self.peek(), Token::Op(op) if op == "*") {
                        self.advance();
                        let name = self.key_name()?;
                        left = Expr::DescendantMulti(Box::new(left), name);
                    } else {
                        let name = self.key_name()?;
                        left = Expr::DescendantSelect(Box::new(left), name);
                    }
                }
                Token::Question => {
                    self.advance();
                    left = match left {
                        Expr::Select(target, field) => Expr::SafeSelect(target, field),
                        Expr::Index(target, index) => Expr::SafeIndex(target, index),
                        Expr::AttrSelect(target, key) => Expr::SafeAttr(target, key),
                        _ => return Err(self.error("unexpected '?'")),
                    };
                }
                Token::LBracket => {
                    self.advance();
                    if self.peek() == &Token::Question {
                        self.advance();
                        self.expect(Token::LParen)?;
                        let predicate = self.parse_expr(0)?;
                        self.expect(Token::RParen)?;
                        self.expect(Token::RBracket)?;
                        left = Expr::Filter(Box::new(left), Box::new(predicate));
                        continue;
                    }
                    let index = self.parse_expr(0)?;
                    self.expect(Token::RBracket)?;
                    left = Expr::Index(Box::new(left), Box::new(index));
                }
                Token::LParen => {
                    if matches!(left, Expr::Array(_) | Expr::Object(_)) {
                        break;
                    }
                    self.advance();
                    let mut args = Vec::new();
                    if self.peek() != &Token::RParen {
                        loop {
                            args.push(self.parse_expr(0)?);
                            if self.peek() == &Token::Comma {
                                self.advance();
                                if self.peek() == &Token::RParen {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(Token::RParen)?;
                    if let Expr::Infix(name, first, second) = &left {
                        if matches!(name.as_str(), "join" | "leftJoin" | "outerJoin") {
                            let mut call_args = vec![(**first).clone(), (**second).clone()];
                            call_args.extend(args);
                            left = Expr::Call(Box::new(Expr::Var(name.clone())), call_args);
                            continue;
                        }
                    }
                    left = Expr::Call(Box::new(left), args);
                }
                Token::Op(op) => {
                    if op == "!" && is_assertable(&left) {
                        self.advance();
                        left = Expr::Assert(Box::new(left));
                        continue;
                    }
                    if op == "<~" {
                        if 65 < min_bp {
                            break;
                        }
                        self.advance();
                        let right = self.parse_expr(66)?;
                        left = Expr::MetaAssign(Box::new(left), Box::new(right));
                        continue;
                    }
                    let (lbp, rbp, binary) = match op.as_str() {
                        "+" => (70, 71, BinOp::Add),
                        "-" => (70, 71, BinOp::Subtract),
                        "*" => (80, 81, BinOp::Multiply),
                        "/" => (80, 81, BinOp::Divide),
                        "%" => (80, 81, BinOp::Modulo),
                        "++" => (10, 11, BinOp::Concat),
                        "<<" => (10, 11, BinOp::Append),
                        ">>" => (10, 11, BinOp::Prepend),
                        "--" => (10, 11, BinOp::Difference),
                        "==" => (50, 51, BinOp::Equal),
                        "~=" => (50, 51, BinOp::CoercingEqual),
                        "!=" => (50, 51, BinOp::NotEqual),
                        "<" => (60, 61, BinOp::Less),
                        "<=" => (60, 61, BinOp::LessEqual),
                        ">" => (60, 61, BinOp::Greater),
                        ">=" => (60, 61, BinOp::GreaterEqual),
                        _ => break,
                    };
                    if lbp < min_bp {
                        break;
                    }
                    self.advance();
                    let right = self.parse_expr(rbp)?;
                    left = Expr::Binary(binary, Box::new(left), Box::new(right));
                }
                Token::Ident(name) => {
                    if name == "and" {
                        if 40 < min_bp {
                            break;
                        }
                        self.advance();
                        let right = self.parse_expr(41)?;
                        left = Expr::Binary(BinOp::And, Box::new(left), Box::new(right));
                    } else if name == "or" {
                        if 30 < min_bp {
                            break;
                        }
                        self.advance();
                        let right = self.parse_expr(31)?;
                        left = Expr::Binary(BinOp::Or, Box::new(left), Box::new(right));
                    } else if name == "default" {
                        if 5 < min_bp {
                            break;
                        }
                        self.advance();
                        let right = self.parse_expr(6)?;
                        left = Expr::Default(Box::new(left), Box::new(right));
                    } else if name == "as" {
                        if 65 < min_bp {
                            break;
                        }
                        self.advance();
                        let type_name = self.parse_type_reference()?;
                        let options = if self.peek() == &Token::LBrace {
                            Some(Box::new(self.parse_object()?))
                        } else {
                            None
                        };
                        left = Expr::As(Box::new(left), type_name, options);
                    } else if name == "is" {
                        if 60 < min_bp {
                            break;
                        }
                        self.advance();
                        let type_name = self.parse_type_reference()?;
                        left = Expr::Is(Box::new(left), type_name);
                    } else if name == "match"
                        && matches!(self.tokens.get(self.pos + 1), Some(Token::LBrace))
                    {
                        if 20 < min_bp {
                            break;
                        }
                        self.advance();
                        left = self.parse_match(left)?;
                    } else if name == "update"
                        && matches!(self.tokens.get(self.pos + 1), Some(Token::LBrace))
                        && matches!(
                            self.tokens.get(self.pos + 2),
                            Some(Token::Ident(word)) if word == "case"
                        )
                    {
                        if 20 < min_bp {
                            break;
                        }
                        self.advance();
                        left = self.parse_update_cases(left)?;
                    } else if is_reserved(&name) {
                        break;
                    } else if name == "with" && is_with_call(&left) {
                        self.advance();
                        let arg = self.parse_expr(0)?;
                        left = append_replace_arg(left, vec![arg])?;
                        continue;
                    } else {
                        let next_is_terminator = match self.tokens.get(self.pos + 1) {
                            Some(Token::Eof)
                            | Some(Token::Comma)
                            | Some(Token::RBrace)
                            | Some(Token::RBracket)
                            | Some(Token::RParen)
                            | Some(Token::Colon)
                            | Some(Token::Semi) => true,
                            Some(Token::Ident(next)) if next == "else" => true,
                            _ => false,
                        };
                        if next_is_terminator {
                            self.advance();
                            left = Expr::Call(Box::new(Expr::Var(name.clone())), vec![left]);
                            continue;
                        }
                        if 20 < min_bp {
                            break;
                        }
                        self.advance();
                        let right = self.parse_expr(21)?;
                        left = Expr::Infix(name.clone(), Box::new(left), Box::new(right));
                    }
                }
                _ => break,
            }
        }
        Ok(left)
    }

    /// Parses a literal, prefix operator, grouped expression, or collection.
    fn parse_prefix(&mut self) -> Result<Expr, DwError> {
        match self.peek().clone() {
            Token::Number(text) => {
                self.advance();
                let number = Number::parse(&text)
                    .ok_or_else(|| DwError::new(format!("invalid number {text}")))?;
                Ok(Expr::Number(number))
            }
            Token::Str(text) => {
                self.advance();
                Ok(Expr::String(text))
            }
            Token::Literal(text) => {
                self.advance();
                Ok(Expr::Literal(text))
            }
            Token::Regex(pattern) => {
                self.advance();
                Ok(Expr::Regex(pattern))
            }
            Token::Interp(parts) => {
                self.advance();
                let mut segments = Vec::new();
                for part in parts {
                    match part {
                        InterpPart::Text(text) => segments.push(InterpSegment::Text(text)),
                        InterpPart::Expr(text) => {
                            segments.push(InterpSegment::Expr(parse_expression(&text)?));
                        }
                    }
                }
                Ok(Expr::Interp(segments))
            }
            Token::Ident(name) => match name.as_str() {
                "null" => {
                    self.advance();
                    Ok(Expr::Null)
                }
                "true" => {
                    self.advance();
                    Ok(Expr::Bool(true))
                }
                "false" => {
                    self.advance();
                    Ok(Expr::Bool(false))
                }
                "if" => self.parse_if(),
                "do" => self.parse_do(),
                "using" => self.parse_using(),
                "not" => {
                    self.advance();
                    if starts_primary(self.peek()) {
                        let inner = self.parse_expr(0)?;
                        Ok(Expr::Unary(UnOp::Not, Box::new(inner)))
                    } else {
                        Ok(Expr::Var("not".to_string()))
                    }
                }
                _ if is_reserved(&name) => Err(self.error("unexpected keyword")),
                _ => {
                    self.advance();
                    Ok(Expr::Var(name))
                }
            },
            Token::Op(op) if op == "-" => {
                self.advance();
                let inner = self.parse_expr(90)?;
                Ok(Expr::Unary(UnOp::Negate, Box::new(inner)))
            }
            Token::Op(op) if op == "+" => {
                self.advance();
                let inner = self.parse_expr(90)?;
                Ok(inner)
            }
            Token::Op(op) if op == "!" => {
                self.advance();
                let inner = self.parse_expr(90)?;
                Ok(Expr::Unary(UnOp::Not, Box::new(inner)))
            }
            Token::At => {
                let mut annotations = Vec::new();
                while self.peek() == &Token::At {
                    self.advance();
                    let name = match self.advance() {
                        Token::Ident(name) => name,
                        other => {
                            return Err(DwError::new(format!(
                                "expected annotation name, found {other:?}"
                            )))
                        }
                    };
                    self.expect(Token::LParen)?;
                    let mut args = Vec::new();
                    if self.peek() != &Token::RParen {
                        loop {
                            let arg_name = match self.advance() {
                                Token::Ident(arg_name) => arg_name,
                                other => {
                                    return Err(DwError::new(format!(
                                        "expected annotation argument, found {other:?}"
                                    )))
                                }
                            };
                            if !matches!(self.peek(), Token::Op(op) if op == "=") {
                                return Err(self.error("expected '=' in annotation argument"));
                            }
                            self.advance();
                            let value = self.parse_expr(0)?;
                            args.push((arg_name, value));
                            if self.peek() == &Token::Comma {
                                self.advance();
                                if self.peek() == &Token::RParen {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(Token::RParen)?;
                    annotations.push((name, args));
                }
                let inner = self.parse_expr(0)?;
                Ok(Expr::Annotated(annotations, Box::new(inner)))
            }
            Token::LParen => self.parse_paren(),
            Token::LBracket => self.parse_array(),
            Token::LBrace => self.parse_object(),
            _ => Err(self.error("unexpected token")),
        }
    }

    /// Parses `match { case pattern -> body ... else -> body }`.
    fn parse_match(&mut self, subject: Expr) -> Result<Expr, DwError> {
        self.expect(Token::LBrace)?;
        let mut arms = Vec::new();
        loop {
            if self.ident() == Some("case") {
                self.advance();
                let pattern = self.parse_match_pattern()?;
                self.expect(Token::Arrow)?;
                let body = self.parse_expr(0)?;
                arms.push((pattern, body));
            } else if self.ident() == Some("else")
                && matches!(self.tokens.get(self.pos + 1), Some(Token::Arrow))
            {
                self.advance();
                self.advance();
                let body = self.parse_expr(0)?;
                arms.push((MatchPattern::Else, body));
            } else {
                break;
            }
            if self.peek() == &Token::Comma {
                self.advance();
            }
        }
        self.expect(Token::RBrace)?;
        Ok(Expr::Match(Box::new(subject), arms))
    }

    /// Parses one match pattern.
    fn parse_match_pattern(&mut self) -> Result<MatchPattern, DwError> {
        if self.ident() == Some("is") {
            self.advance();
            let type_name = self.type_name()?;
            return Ok(MatchPattern::Type {
                binding: None,
                type_name,
            });
        }
        if matches!(self.ident(), Some("null" | "true" | "false")) {
            let literal = self.parse_pattern_literal()?;
            return Ok(MatchPattern::Literal(literal));
        }
        if let Some(name) = self.ident().map(str::to_string) {
            let next = self.tokens.get(self.pos + 1).cloned();
            match next {
                Some(Token::Ident(word)) if word == "is" => {
                    self.advance();
                    self.advance();
                    let type_name = self.type_name()?;
                    return Ok(MatchPattern::Type {
                        binding: Some(name),
                        type_name,
                    });
                }
                Some(Token::Colon) => {
                    self.advance();
                    self.advance();
                    let literal = self.parse_pattern_literal()?;
                    return Ok(MatchPattern::NamedLiteral {
                        binding: name,
                        literal,
                    });
                }
                Some(Token::Ident(word)) if word == "if" => {
                    self.advance();
                    self.advance();
                    let condition = if self.peek() == &Token::LParen {
                        self.advance();
                        let condition = self.parse_expr(0)?;
                        self.expect(Token::RParen)?;
                        condition
                    } else {
                        self.parse_expr(0)?
                    };
                    return Ok(MatchPattern::Guard {
                        binding: name,
                        condition,
                    });
                }
                Some(Token::Ident(word)) if word == "matches" => {
                    self.advance();
                    self.advance();
                    return match self.advance() {
                        Token::Regex(pattern) => Ok(MatchPattern::Regex {
                            binding: Some(name),
                            pattern,
                        }),
                        other => Err(DwError::new(format!(
                            "expected regular expression, found {other:?}"
                        ))),
                    };
                }
                _ => return Err(self.error("unsupported match pattern")),
            }
        }
        match self.peek().clone() {
            Token::LBracket => self.parse_array_pattern(),
            Token::LBrace => self.parse_object_pattern(),
            Token::Number(_) | Token::Str(_) | Token::Ident(_) | Token::Regex(_) => {
                let literal = self.parse_pattern_literal()?;
                Ok(MatchPattern::Literal(literal))
            }
            _ => Err(self.error("unsupported match pattern")),
        }
    }

    /// Parses a literal pattern value.
    fn parse_pattern_literal(&mut self) -> Result<Expr, DwError> {
        match self.advance() {
            Token::Number(text) => Number::parse(&text)
                .map(Expr::Number)
                .ok_or_else(|| DwError::new(format!("invalid number {text}"))),
            Token::Str(text) => Ok(Expr::String(text)),
            Token::Ident(word) if word == "null" => Ok(Expr::Null),
            Token::Ident(word) if word == "true" => Ok(Expr::Bool(true)),
            Token::Ident(word) if word == "false" => Ok(Expr::Bool(false)),
            other => Err(DwError::new(format!(
                "unsupported match pattern near {other:?}"
            ))),
        }
    }

    /// Parses an array match pattern, including `[head ~ tail]`.
    fn parse_array_pattern(&mut self) -> Result<MatchPattern, DwError> {
        self.expect(Token::LBracket)?;
        if self.peek() == &Token::RBracket {
            self.advance();
            return Ok(MatchPattern::Array(Vec::new()));
        }
        let first = self.parse_array_element_pattern()?;
        if !matches!(self.peek(), Token::Op(op) if op == "~") {
            return Err(self.error("unsupported match pattern"));
        }
        self.advance();
        let tail = self.parse_array_element_pattern()?;
        self.expect(Token::RBracket)?;
        Ok(MatchPattern::ArrayCons {
            head: Box::new(first),
            tail: Box::new(tail),
        })
    }

    /// Parses an array element or tail pattern, which may bind a name.
    fn parse_array_element_pattern(&mut self) -> Result<MatchPattern, DwError> {
        if self.peek() == &Token::LBracket {
            return self.parse_array_pattern();
        }
        match self.peek().clone() {
            Token::Ident(name) if !is_reserved(&name) => {
                self.advance();
                Ok(MatchPattern::Bind(name))
            }
            Token::Number(_) | Token::Str(_) | Token::Ident(_) | Token::Regex(_) => {
                let literal = self.parse_pattern_literal()?;
                Ok(MatchPattern::Literal(literal))
            }
            _ => Err(self.error("unsupported match pattern")),
        }
    }

    /// Parses an object match pattern in the `{ key: value ~ tail }` form.
    fn parse_object_pattern(&mut self) -> Result<MatchPattern, DwError> {
        self.expect(Token::LBrace)?;
        if self.peek() == &Token::RBrace {
            self.advance();
            return Ok(MatchPattern::EmptyObject);
        }
        let key = match self.advance() {
            Token::Ident(name) => name,
            other => {
                return Err(DwError::new(format!(
                    "expected object pattern key, found {other:?}"
                )))
            }
        };
        self.expect(Token::Colon)?;
        let value = match self.advance() {
            Token::Ident(name) => name,
            other => {
                return Err(DwError::new(format!(
                    "expected object pattern value, found {other:?}"
                )))
            }
        };
        if !matches!(self.peek(), Token::Op(op) if op == "~") {
            return Err(self.error("expected '~' in object pattern"));
        }
        self.advance();
        let tail = match self.advance() {
            Token::Ident(name) => name,
            other => {
                return Err(DwError::new(format!(
                    "expected object pattern tail, found {other:?}"
                )))
            }
        };
        self.expect(Token::RBrace)?;
        Ok(MatchPattern::ObjectCons { key, value, tail })
    }

    /// Parses a type name after `is`, `:` or a cast.
    fn type_name(&mut self) -> Result<String, DwError> {
        match self.advance() {
            Token::Ident(name) => Ok(name),
            other => Err(DwError::new(format!("expected type name, found {other:?}"))),
        }
    }

    /// Parses a type reference, including generic arguments such as `Box<Number>`.
    fn parse_type_reference(&mut self) -> Result<String, DwError> {
        let mut text = match self.advance() {
            Token::Ident(name) => name,
            other => return Err(DwError::new(format!("expected type name, found {other:?}"))),
        };
        if !matches!(self.peek(), Token::Op(op) if op == "<") {
            return Ok(text);
        }
        self.advance();
        text.push('<');
        let mut depth = 0usize;
        loop {
            match self.advance() {
                Token::Op(op) if op == "<" => {
                    depth += 1;
                    text.push('<');
                }
                Token::Op(op) if op == ">" => {
                    if depth == 0 {
                        text.push('>');
                        break;
                    }
                    depth -= 1;
                    text.push('>');
                }
                Token::Op(op) => text.push_str(&op),
                Token::Ident(name) => text.push_str(&name),
                Token::Str(value) => {
                    text.push('"');
                    text.push_str(&value.replace('"', "\\\""));
                    text.push('"');
                }
                Token::Comma => text.push(','),
                Token::Colon => text.push(':'),
                Token::Question => text.push('?'),
                Token::LBrace => text.push('{'),
                Token::RBrace => text.push('}'),
                Token::LBracket => text.push('['),
                Token::RBracket => text.push(']'),
                Token::LParen => text.push('('),
                Token::RParen => text.push(')'),
                Token::At => text.push('@'),
                Token::Hash => text.push('#'),
                Token::Eof => return Err(DwError::new("unterminated type parameters")),
                other => {
                    return Err(DwError::new(format!(
                        "invalid type parameter near {other:?}"
                    )))
                }
            }
        }
        Ok(text)
    }

    /// Parses `do { declarations --- body }`.
    fn parse_do(&mut self) -> Result<Expr, DwError> {
        self.advance();
        self.expect(Token::LBrace)?;
        let mut declarations = Vec::new();
        loop {
            if self.peek() == &Token::DoSeparator {
                self.advance();
                break;
            }
            if self.peek() == &Token::RBrace {
                return Err(self.error("expected '---' in do block"));
            }
            let kind = match self.ident() {
                Some(name @ ("var" | "type")) => name.to_string(),
                _ => return Err(self.error("expected a declaration or '---' in do block")),
            };
            self.advance();
            if kind == "type" {
                let name = match self.advance() {
                    Token::Ident(name) => name,
                    other => {
                        return Err(DwError::new(format!("expected type name, found {other:?}")))
                    }
                };
                let mut params = Vec::new();
                if matches!(self.peek(), Token::Op(op) if op == "<") {
                    self.advance();
                    loop {
                        match self.advance() {
                            Token::Ident(param) => params.push(param),
                            Token::Comma => {}
                            Token::Op(op) if op == ">" => break,
                            other => {
                                return Err(DwError::new(format!(
                                    "invalid type parameter near {other:?}"
                                )))
                            }
                        }
                    }
                }
                if !matches!(self.peek(), Token::Op(op) if op == "=") {
                    return Err(self.error("expected '=' in type declaration"));
                }
                self.advance();
                let start = self.pos;
                let index = self.declaration_end(start)?;
                let text = tokens_to_text(&self.tokens[start..index])?;
                self.pos = index;
                declarations.push((name.clone(), Expr::TypeDecl(name, params, text)));
                continue;
            }
            let name = match self.advance() {
                Token::Ident(name) if !is_reserved(&name) => name,
                other => {
                    return Err(DwError::new(format!(
                        "expected variable name, found {other:?}"
                    )))
                }
            };
            if self.peek() == &Token::Colon {
                self.advance();
                match self.advance() {
                    Token::Ident(_) => {}
                    other => {
                        return Err(DwError::new(format!("expected type name, found {other:?}")))
                    }
                }
            }
            if !matches!(self.peek(), Token::Op(op) if op == "=") {
                return Err(self.error("expected '=' in variable declaration"));
            }
            self.advance();
            let start = self.pos;
            let index = self.declaration_end(start)?;
            let value = parse_tokens(&self.tokens[start..index])?;
            self.pos = index;
            declarations.push((name, value));
        }
        if declarations.is_empty() {
            return Err(DwError::new("do block requires a declaration"));
        }
        let start = self.pos;
        let mut index = self.pos;
        let mut depth = 0i32;
        loop {
            match self.tokens.get(index) {
                Some(Token::RBrace) if depth == 0 => break,
                Some(Token::LBrace) => depth += 1,
                Some(Token::RBrace) => depth -= 1,
                Some(Token::Eof) | None => return Err(self.error("unterminated do block")),
                _ => {}
            }
            index += 1;
        }
        let body = parse_tokens(&self.tokens[start..index])?;
        self.pos = index;
        self.expect(Token::RBrace)?;
        Ok(Expr::Do(declarations, Box::new(body)))
    }

    /// Finds the end of one declaration inside a `do` block.
    fn declaration_end(&self, start: usize) -> Result<usize, DwError> {
        let mut index = start;
        let mut depth = 0i32;
        loop {
            match self.tokens.get(index) {
                Some(Token::DoSeparator) | Some(Token::RBrace) if depth == 0 => break,
                Some(Token::Ident(word))
                    if depth == 0 && matches!(word.as_str(), "var" | "type" | "ns") =>
                {
                    break
                }
                Some(Token::LParen) | Some(Token::LBracket) | Some(Token::LBrace) => {
                    depth += 1;
                }
                Some(Token::RParen) | Some(Token::RBracket) => depth -= 1,
                Some(Token::RBrace) => depth -= 1,
                Some(Token::Eof) | None => {
                    return Err(DwError::new("unterminated do block declaration"))
                }
                _ => {}
            }
            index += 1;
        }
        Ok(index)
    }

    /// Parses `update { case ... -> ... }` rules.
    fn parse_update_cases(&mut self, target: Expr) -> Result<Expr, DwError> {
        self.expect(Token::LBrace)?;
        let mut rules = Vec::new();
        while self.ident() == Some("case") {
            self.advance();
            let binding = if matches!(self.peek(), Token::Ident(word) if word != "at") {
                match self.advance() {
                    Token::Ident(name) => Some(name),
                    _ => unreachable!(),
                }
            } else {
                None
            };
            if binding.is_some() {
                if self.ident() != Some("at") {
                    return Err(self.error("expected 'at' in update case"));
                }
                self.advance();
            }
            let mut path = Vec::new();
            while self.peek() == &Token::Dot {
                self.advance();
                path.push(self.key_name()?);
            }
            if path.is_empty() {
                return Err(self.error("update case requires a path"));
            }
            self.expect(Token::Arrow)?;
            let body = self.parse_expr(0)?;
            rules.push(crate::ast::UpdateRule {
                binding,
                path,
                body,
            });
            if self.peek() == &Token::Comma {
                self.advance();
            }
        }
        if rules.is_empty() {
            return Err(DwError::new("update block requires a case rule"));
        }
        self.expect(Token::RBrace)?;
        Ok(Expr::UpdateCases(Box::new(target), rules))
    }

    /// Parses `using (name = expression, ...) body`.
    fn parse_using(&mut self) -> Result<Expr, DwError> {
        self.advance();
        self.expect(Token::LParen)?;
        if self.peek() == &Token::RParen {
            return Err(self.error("using requires at least one declaration"));
        }
        let mut declarations: Vec<(String, Expr)> = Vec::new();
        loop {
            let name = match self.advance() {
                Token::Ident(name) if !is_reserved(&name) => name,
                other => {
                    return Err(DwError::new(format!(
                        "expected variable name, found {other:?}"
                    )))
                }
            };
            if self.peek() == &Token::Colon {
                return Err(DwError::new("typed using declarations are not supported"));
            }
            if !matches!(self.peek(), Token::Op(op) if op == "=") {
                return Err(self.error("expected '=' in using declaration"));
            }
            self.advance();
            let value = self.parse_expr(0)?;
            if declarations.iter().any(|(existing, _)| existing == &name) {
                return Err(DwError::new(format!("duplicate using name '{name}'")));
            }
            declarations.push((name, value));
            match self.peek().clone() {
                Token::Comma => {
                    self.advance();
                    if self.peek() == &Token::RParen {
                        return Err(self.error("trailing comma in using"));
                    }
                }
                Token::RParen => break,
                _ => return Err(self.error("expected ',' or ')' in using")),
            }
        }
        self.advance();
        let body = self.parse_expr(0)?;
        Ok(Expr::Using(declarations, Box::new(body)))
    }

    /// Parses `if (condition) then else otherwise`.
    fn parse_if(&mut self) -> Result<Expr, DwError> {
        self.advance();
        let condition = if self.peek() == &Token::LParen {
            self.advance();
            let condition = self.parse_expr(0)?;
            self.expect(Token::RParen)?;
            condition
        } else {
            self.parse_expr(0)?
        };
        let then_branch = self.parse_expr(0)?;
        if self.ident() != Some("else") {
            return Err(self.error("expected 'else'"));
        }
        self.advance();
        let else_branch = self.parse_expr(0)?;
        Ok(Expr::If(
            Box::new(condition),
            Box::new(then_branch),
            Box::new(else_branch),
        ))
    }

    /// Parses a parenthesized expression or lambda.
    fn parse_paren(&mut self) -> Result<Expr, DwError> {
        let saved = self.pos;
        if let Some(lambda) = self.try_lambda()? {
            return Ok(lambda);
        }
        self.pos = saved;
        self.advance();
        let expr = self.parse_expr(0)?;
        self.expect(Token::RParen)?;
        Ok(expr)
    }

    /// Tries to parse a parenthesized lambda, returning `None` if the tokens do not match.
    fn try_lambda(&mut self) -> Result<Option<Expr>, DwError> {
        self.advance();
        let mut params = Vec::new();
        if self.peek() != &Token::RParen {
            loop {
                match self.advance() {
                    Token::Ident(name) if !is_reserved(&name) => {
                        let mut type_name = None;
                        if self.peek() == &Token::Colon {
                            self.advance();
                            match self.advance() {
                                Token::Ident(name) => type_name = Some(name),
                                _ => return Ok(None),
                            }
                        }
                        let mut default = None;
                        if matches!(self.peek(), Token::Op(op) if op == "=") {
                            self.advance();
                            default = Some(self.parse_expr(0)?);
                        }
                        params.push(Param {
                            name,
                            default,
                            type_name,
                        });
                    }
                    _ => return Ok(None),
                }
                match self.advance() {
                    Token::Comma => {
                        if self.peek() == &Token::RParen {
                            break;
                        }
                    }
                    Token::RParen => break,
                    _ => return Ok(None),
                }
            }
        } else {
            self.advance();
        }
        if self.peek() != &Token::Arrow {
            return Ok(None);
        }
        self.advance();
        let body = self.parse_expr(0)?;
        Ok(Some(Expr::Lambda(params, Box::new(body))))
    }

    /// Parses an array literal, including array cons with `~`.
    fn parse_array(&mut self) -> Result<Expr, DwError> {
        self.advance();
        if self.peek() == &Token::RBracket {
            self.advance();
            return Ok(Expr::Array(Vec::new()));
        }
        let first = self.parse_expr(0)?;
        if matches!(self.peek(), Token::Op(op) if op == "~") {
            self.advance();
            let tail = self.parse_expr(0)?;
            self.expect(Token::RBracket)?;
            return Ok(Expr::ArrayCons(Box::new(first), Box::new(tail)));
        }
        let mut items = vec![first];
        loop {
            match self.peek().clone() {
                Token::Comma => {
                    self.advance();
                    if self.peek() == &Token::RBracket {
                        self.advance();
                        break;
                    }
                    items.push(self.parse_expr(0)?);
                }
                Token::RBracket => {
                    self.advance();
                    break;
                }
                _ => return Err(self.error("expected ',' or ']'")),
            }
        }
        Ok(Expr::Array(items))
    }

    /// Parses an object literal with static or computed keys.
    fn parse_object(&mut self) -> Result<Expr, DwError> {
        self.advance();
        let mut entries = Vec::new();
        if self.peek() == &Token::RBrace {
            self.advance();
            return Ok(Expr::Object(entries));
        }
        loop {
            let (key, attributes) = match self.peek().clone() {
                Token::Ident(name) => {
                    if is_reserved(&name) {
                        return Err(DwError::new(format!(
                            "reserved word '{name}' cannot be an unquoted object key"
                        )));
                    }
                    self.advance();
                    let key = if self.peek() == &Token::Hash {
                        self.advance();
                        let local = match self.advance() {
                            Token::Ident(local) | Token::Str(local) => local,
                            other => {
                                return Err(DwError::new(format!(
                                    "expected local name, found {other:?}"
                                )))
                            }
                        };
                        format!("{name}#{local}")
                    } else {
                        name
                    };
                    (Expr::String(key), self.parse_object_attributes()?)
                }
                Token::Str(text) => {
                    self.advance();
                    let key = if self.peek() == &Token::Hash {
                        self.advance();
                        let local = match self.advance() {
                            Token::Ident(local) | Token::Str(local) => local,
                            other => {
                                return Err(DwError::new(format!(
                                    "expected local name, found {other:?}"
                                )))
                            }
                        };
                        format!("{text}#{local}")
                    } else {
                        text
                    };
                    (Expr::String(key), self.parse_object_attributes()?)
                }
                Token::Number(text) => {
                    self.advance();
                    (Expr::String(text), self.parse_object_attributes()?)
                }
                Token::LParen => {
                    self.advance();
                    let key = self.parse_expr(0)?;
                    self.expect(Token::RParen)?;
                    (key, self.parse_object_attributes()?)
                }
                _ => return Err(self.error("expected object key")),
            };
            if self.peek() != &Token::Colon {
                return Err(self.error("expected ':' after key"));
            }
            self.advance();
            let value = self.parse_expr(0)?;
            if matches!(self.peek(), Token::Op(op) if op == "~") {
                if !entries.is_empty() || attributes.is_some() {
                    return Err(self.error("object spread requires exactly one head entry"));
                }
                self.advance();
                let tail = self.parse_expr(0)?;
                self.expect(Token::RBrace)?;
                return Ok(Expr::ObjectSpread(
                    Box::new(key),
                    Box::new(value),
                    Box::new(tail),
                ));
            }
            entries.push((key, value, attributes));
            match self.peek().clone() {
                Token::Comma => {
                    self.advance();
                    if self.peek() == &Token::RBrace {
                        self.advance();
                        break;
                    }
                }
                Token::RBrace => {
                    self.advance();
                    break;
                }
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
        Ok(Expr::Object(entries))
    }

    /// Parses an optional `@(object)` attribute block after an object key.
    fn parse_object_attributes(&mut self) -> Result<Option<Expr>, DwError> {
        if self.peek() != &Token::At {
            return Ok(None);
        }
        self.advance();
        self.expect(Token::LParen)?;
        let attributes = if self.attribute_entry_ahead() {
            self.parse_attribute_entries()?
        } else {
            self.parse_expr(0)?
        };
        self.expect(Token::RParen)?;
        Ok(Some(attributes))
    }

    /// Reports whether the attribute block starts with `key: value` entries.
    fn attribute_entry_ahead(&self) -> bool {
        matches!(
            (self.tokens.get(self.pos), self.tokens.get(self.pos + 1)),
            (
                Some(Token::Ident(_) | Token::Str(_) | Token::Number(_)),
                Some(Token::Colon)
            )
        )
    }

    /// Parses `key: value` attribute entries without surrounding braces.
    fn parse_attribute_entries(&mut self) -> Result<Expr, DwError> {
        let mut entries = Vec::new();
        loop {
            let key = match self.advance() {
                Token::Ident(name) | Token::Str(name) | Token::Number(name) => name,
                other => {
                    return Err(DwError::new(format!(
                        "expected attribute name, found {other:?}"
                    )))
                }
            };
            if self.peek() != &Token::Colon {
                return Err(self.error("expected ':' after attribute name"));
            }
            self.advance();
            let value = self.parse_expr(0)?;
            entries.push((Expr::String(key), value, None));
            if self.peek() == &Token::Comma {
                self.advance();
                if self.peek() == &Token::RParen {
                    break;
                }
                continue;
            }
            break;
        }
        Ok(Expr::Object(entries))
    }
}

/// Returns whether an expression is a call that accepts a trailing `with` argument.
fn is_with_call(expr: &Expr) -> bool {
    let accepted = |name: &str| matches!(name, "replace" | "replaceAll" | "update" | "mask");
    match expr {
        Expr::Infix(name, _, _) => accepted(name),
        Expr::Call(callee, _) => {
            matches!(callee.as_ref(), Expr::Var(name) if accepted(name))
        }
        _ => false,
    }
}

/// Appends the argument following `with` to a replacement call.
fn append_replace_arg(expr: Expr, mut args: Vec<Expr>) -> Result<Expr, DwError> {
    match expr {
        Expr::Infix(name, first, second) => {
            let mut call_args = vec![*first, *second];
            call_args.append(&mut args);
            Ok(Expr::Call(Box::new(Expr::Var(name)), call_args))
        }
        Expr::Call(callee, mut existing) => {
            existing.append(&mut args);
            Ok(Expr::Call(callee, existing))
        }
        _ => Err(DwError::new("unexpected use of with")),
    }
}

/// Returns whether an expression can take a postfix non-null assertion.
fn is_assertable(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Select(..) | Expr::Index(..) | Expr::AttrSelect(..)
    )
}

/// Reconstructs source-like text for a token slice used in type declarations.
fn tokens_to_text(tokens: &[Token]) -> Result<String, DwError> {
    let mut out = String::new();
    for token in tokens {
        match token {
            Token::Ident(name) => out.push_str(name),
            Token::Number(text) => out.push_str(text),
            Token::Str(text) => {
                out.push('"');
                out.push_str(&text.replace('\\', "\\\\").replace('"', "\\\""));
                out.push('"');
            }
            Token::Op(op) => out.push_str(op),
            Token::Comma => out.push(','),
            Token::Colon => out.push(':'),
            Token::Question => out.push('?'),
            Token::Dot => out.push('.'),
            Token::LBrace => out.push('{'),
            Token::RBrace => out.push('}'),
            Token::LBracket => out.push('['),
            Token::RBracket => out.push(']'),
            Token::LParen => out.push('('),
            Token::RParen => out.push(')'),
            Token::At => out.push('@'),
            Token::Hash => out.push('#'),
            Token::Arrow => out.push_str("->"),
            other => {
                return Err(DwError::new(format!(
                    "unsupported token in type declaration: {other:?}"
                )))
            }
        }
    }
    Ok(out)
}

/// Returns whether `name` is a reserved word that cannot name a binding or key.
fn is_reserved(name: &str) -> bool {
    matches!(
        name,
        "if" | "else"
            | "unless"
            | "using"
            | "as"
            | "is"
            | "null"
            | "true"
            | "false"
            | "default"
            | "case"
            | "fun"
            | "input"
            | "output"
            | "ns"
            | "type"
            | "import"
            | "var"
            | "and"
            | "or"
            | "throw"
            | "do"
            | "for"
    )
}

/// Returns whether `token` can begin a primary expression.
fn starts_primary(token: &Token) -> bool {
    matches!(
        token,
        Token::Ident(_)
            | Token::Number(_)
            | Token::Str(_)
            | Token::Literal(_)
            | Token::Interp(_)
            | Token::Regex(_)
            | Token::LParen
            | Token::LBracket
            | Token::LBrace
            | Token::At
    )
}
