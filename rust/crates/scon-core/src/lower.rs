use std::path::PathBuf;

use rowan::{NodeOrToken, TextRange};

use crate::error::{Error, ErrorCode, Result};
use crate::ir::{
    ArrayItem, AstValue, Document, Field, LocalMember, Location, ObjectBody, ObjectSpread,
    SconPath, Span, StringPart, StringValue,
};
use crate::source::LineIndex;
use crate::syntax::{SyntaxKind, SyntaxNode, SyntaxParse, parse_syntax};

pub(crate) fn parse_document(source: &str, file: Option<PathBuf>) -> Result<Document> {
    let syntax = parse_syntax(source);
    lower_document(source, &syntax, file)
}

pub(crate) fn lower_document(
    source: &str,
    syntax: &SyntaxParse,
    file: Option<PathBuf>,
) -> Result<Document> {
    if let Some(error) = syntax.errors().first() {
        return Err(source_error(
            source,
            file,
            error.code,
            &error.message,
            error.range,
        ));
    }

    Lowerer {
        source,
        file,
        line_index: LineIndex::new(source),
    }
    .document(syntax.syntax())
}

struct Lowerer<'a> {
    source: &'a str,
    file: Option<PathBuf>,
    line_index: LineIndex,
}

impl Lowerer<'_> {
    fn document(&self, root: SyntaxNode) -> Result<Document> {
        let body_node = if let Some(object) = child(&root, SyntaxKind::Object) {
            child(&object, SyntaxKind::ObjectBody)
        } else {
            child(&root, SyntaxKind::ObjectBody)
        }
        .ok_or_else(|| {
            self.error_at_node(ErrorCode::UnexpectedToken, "expected object root", &root)
        })?;

        Ok(Document {
            body: self.object_body(&body_node)?,
            file: self.file.clone(),
            span: Span::new(0, self.source.len()),
        })
    }

    fn object_body(&self, node: &SyntaxNode) -> Result<ObjectBody> {
        let mut body = ObjectBody {
            span: span(node),
            ..ObjectBody::default()
        };
        let mut locals_seen = false;

        for member in node.children() {
            match member.kind() {
                SyntaxKind::ObjectSpread => {
                    if locals_seen {
                        return Err(self.error_at_node(
                            ErrorCode::InvalidSpread,
                            "object spread must appear before local members",
                            &member,
                        ));
                    }
                    let substitution =
                        child(&member, SyntaxKind::Substitution).ok_or_else(|| {
                            self.error_at_node(
                                ErrorCode::UnexpectedToken,
                                "expected substitution after object spread",
                                &member,
                            )
                        })?;
                    let path_node = child(&substitution, SyntaxKind::Path).ok_or_else(|| {
                        self.error_at_node(
                            ErrorCode::UnexpectedToken,
                            "expected substitution path",
                            &substitution,
                        )
                    })?;
                    body.spreads.push(ObjectSpread {
                        path: self.path(&path_node)?,
                        path_span: span(&path_node),
                        loc: self.location(member.text_range().start()),
                        span: span(&member),
                    });
                }
                SyntaxKind::Include => {
                    locals_seen = true;
                    body.members.push(self.include(&member)?);
                }
                SyntaxKind::Field => {
                    locals_seen = true;
                    body.members.push(LocalMember::Field(self.field(&member)?));
                }
                _ => {}
            }
        }
        Ok(body)
    }

    fn include(&self, node: &SyntaxNode) -> Result<LocalMember> {
        let string = child(node, SyntaxKind::StringValue).ok_or_else(|| {
            self.error_at_node(
                ErrorCode::UnexpectedToken,
                "expected literal include path",
                node,
            )
        })?;
        let value = self.string_value(&string, false)?;
        let StringValue::Literal(path) = value else {
            return Err(self.error_at_range(
                ErrorCode::UnexpectedToken,
                "interpolation is not allowed here",
                string.text_range(),
            ));
        };
        Ok(LocalMember::Include {
            path,
            path_span: span(&string),
            loc: self.location(node.text_range().start()),
            span: span(node),
        })
    }

    fn field(&self, node: &SyntaxNode) -> Result<Field> {
        let path_node = child(node, SyntaxKind::Path).ok_or_else(|| {
            self.error_at_node(ErrorCode::UnexpectedToken, "expected field path", node)
        })?;
        let path = self.path(&path_node)?;
        let value_node = node
            .children()
            .find(|child| is_value_kind(child.kind()))
            .ok_or_else(|| {
                self.error_at_node(ErrorCode::UnexpectedToken, "expected field value", node)
            })?;
        let mut value = self.value(&value_node)?;
        if value_node.kind() == SyntaxKind::Object && token(node, SyntaxKind::Equals).is_none() {
            if let AstValue::Object { span, .. } = &mut value {
                span.start_byte = to_usize(path_node.text_range().start());
            }
        }

        Ok(Field {
            path,
            path_span: span(&path_node),
            value,
            loc: self.location(node.text_range().start()),
            span: span(node),
        })
    }

    fn value(&self, node: &SyntaxNode) -> Result<AstValue> {
        match node.kind() {
            SyntaxKind::Object => {
                let body = child(node, SyntaxKind::ObjectBody).ok_or_else(|| {
                    self.error_at_node(ErrorCode::UnexpectedToken, "expected object body", node)
                })?;
                Ok(AstValue::Object {
                    body: self.object_body(&body)?,
                    span: span(node),
                })
            }
            SyntaxKind::Array => self.array(node),
            SyntaxKind::StringValue => Ok(AstValue::String {
                value: self.string_value(node, true)?,
                span: span(node),
            }),
            SyntaxKind::NumberValue => {
                let number = token(node, SyntaxKind::Number).ok_or_else(|| {
                    self.error_at_node(ErrorCode::InvalidNumber, "invalid number", node)
                })?;
                Ok(AstValue::Number {
                    value: number.text().to_string(),
                    span: span(node),
                })
            }
            SyntaxKind::BoolValue => Ok(AstValue::Bool {
                value: token(node, SyntaxKind::TrueKeyword).is_some(),
                span: span(node),
            }),
            SyntaxKind::NullValue => Ok(AstValue::Null { span: span(node) }),
            SyntaxKind::Substitution => {
                let path_node = child(node, SyntaxKind::Path).ok_or_else(|| {
                    self.error_at_node(
                        ErrorCode::UnexpectedToken,
                        "expected substitution path",
                        node,
                    )
                })?;
                Ok(AstValue::Substitution {
                    path: self.path(&path_node)?,
                    path_span: span(&path_node),
                    span: span(node),
                })
            }
            _ => Err(self.error_at_node(ErrorCode::UnexpectedToken, "expected value", node)),
        }
    }

    fn array(&self, node: &SyntaxNode) -> Result<AstValue> {
        let mut items = Vec::new();
        for item in node
            .children()
            .filter(|child| child.kind() == SyntaxKind::ArrayItem)
        {
            if let Some(spread) = child(&item, SyntaxKind::ArraySpread) {
                let substitution = child(&spread, SyntaxKind::Substitution).ok_or_else(|| {
                    self.error_at_node(
                        ErrorCode::UnexpectedToken,
                        "expected substitution after array spread",
                        &spread,
                    )
                })?;
                let path_node = child(&substitution, SyntaxKind::Path).ok_or_else(|| {
                    self.error_at_node(
                        ErrorCode::UnexpectedToken,
                        "expected substitution path",
                        &substitution,
                    )
                })?;
                items.push(ArrayItem::Spread {
                    path: self.path(&path_node)?,
                    path_span: span(&path_node),
                    loc: self.location(spread.text_range().start()),
                    span: span(&spread),
                });
            } else {
                let value = item
                    .children()
                    .find(|child| is_value_kind(child.kind()))
                    .ok_or_else(|| {
                        self.error_at_node(
                            ErrorCode::UnexpectedToken,
                            "expected array value",
                            &item,
                        )
                    })?;
                items.push(ArrayItem::Value(self.value(&value)?));
            }
        }
        Ok(AstValue::Array {
            items,
            span: span(node),
        })
    }

    fn path(&self, node: &SyntaxNode) -> Result<SconPath> {
        let mut path = SconPath::new();
        for segment in node
            .children()
            .filter(|child| child.kind() == SyntaxKind::PathSegment)
        {
            if let Some(identifier) = segment.children_with_tokens().find_map(|element| {
                let NodeOrToken::Token(token) = element else {
                    return None;
                };
                (token.kind() == SyntaxKind::Identifier).then_some(token)
            }) {
                path.push(identifier.text().to_string());
                continue;
            }
            if let Some(string) = child(&segment, SyntaxKind::StringValue) {
                let value = self.string_value(&string, false)?;
                let StringValue::Literal(value) = value else {
                    return Err(self.error_at_range(
                        ErrorCode::UnexpectedToken,
                        "interpolation is not allowed here",
                        string.text_range(),
                    ));
                };
                path.push(value);
                continue;
            }
            return Err(self.error_at_node(
                ErrorCode::UnexpectedToken,
                "expected path segment",
                &segment,
            ));
        }
        if path.is_empty() {
            return Err(self.error_at_node(
                ErrorCode::UnexpectedToken,
                "expected path segment",
                node,
            ));
        }
        Ok(path)
    }

    fn string_value(&self, node: &SyntaxNode, allow_interpolation: bool) -> Result<StringValue> {
        let mut literal = String::new();
        let mut parts = Vec::new();
        let mut interpolated = false;

        for element in node.children_with_tokens() {
            match element {
                NodeOrToken::Token(token) => match token.kind() {
                    SyntaxKind::StringContent => literal.push_str(token.text()),
                    SyntaxKind::StringEscape => {
                        literal.push(self.decode_escape(token.text(), token.text_range())?);
                    }
                    SyntaxKind::Quote => {}
                    _ => {}
                },
                NodeOrToken::Node(substitution)
                    if substitution.kind() == SyntaxKind::Substitution =>
                {
                    if !allow_interpolation {
                        return Err(self.error_at_node(
                            ErrorCode::UnexpectedToken,
                            "interpolation is not allowed here",
                            &substitution,
                        ));
                    }
                    if !literal.is_empty() {
                        parts.push(StringPart::Literal(std::mem::take(&mut literal)));
                    }
                    let path_node = child(&substitution, SyntaxKind::Path).ok_or_else(|| {
                        self.error_at_node(
                            ErrorCode::UnexpectedToken,
                            "expected interpolation path",
                            &substitution,
                        )
                    })?;
                    parts.push(StringPart::Interpolation {
                        path: self.path(&path_node)?,
                        path_span: span(&path_node),
                        span: span(&substitution),
                    });
                    interpolated = true;
                }
                NodeOrToken::Node(child) if child.kind() == SyntaxKind::Error => {
                    return Err(self.error_at_node(
                        ErrorCode::UnexpectedToken,
                        "invalid string",
                        &child,
                    ));
                }
                NodeOrToken::Node(_) => {}
            }
        }

        if interpolated {
            if !literal.is_empty() {
                parts.push(StringPart::Literal(literal));
            }
            Ok(StringValue::Parts(parts))
        } else {
            Ok(StringValue::Literal(literal))
        }
    }

    fn decode_escape(&self, raw: &str, range: TextRange) -> Result<char> {
        let bytes = raw.as_bytes();
        let decoded = match bytes {
            [b'\\', b'"'] => '"',
            [b'\\', b'\\'] => '\\',
            [b'\\', b'/'] => '/',
            [b'\\', b'b'] => '\u{0008}',
            [b'\\', b'f'] => '\u{000c}',
            [b'\\', b'n'] => '\n',
            [b'\\', b'r'] => '\r',
            [b'\\', b't'] => '\t',
            [b'\\', b'$'] => '$',
            [b'\\', b'u', a, b, c, d] => {
                let value = [*a, *b, *c, *d]
                    .into_iter()
                    .try_fold(0u32, |value, byte| {
                        hex_value(byte).map(|hex| value * 16 + hex)
                    })
                    .ok_or_else(|| {
                        self.error_at_range(
                            ErrorCode::InvalidEscape,
                            "invalid unicode escape",
                            range,
                        )
                    })?;
                char::from_u32(value).ok_or_else(|| {
                    self.error_at_range(
                        ErrorCode::InvalidEscape,
                        "invalid unicode scalar value",
                        range,
                    )
                })?
            }
            _ => {
                return Err(self.error_at_range(
                    ErrorCode::InvalidEscape,
                    "invalid string escape",
                    range,
                ));
            }
        };
        Ok(decoded)
    }

    fn location(&self, offset: rowan::TextSize) -> Location {
        let byte = to_usize(offset);
        let position = self.line_index.source_position(self.source, byte);
        Location {
            file: self.file.clone(),
            line: position.line + 1,
            column: position.character + 1,
            span: Span::new(byte, byte),
        }
    }

    fn error_at_node(&self, code: ErrorCode, message: &str, node: &SyntaxNode) -> Error {
        self.error_at_range(code, message, node.text_range())
    }

    fn error_at_range(&self, code: ErrorCode, message: &str, range: TextRange) -> Error {
        source_error(self.source, self.file.clone(), code, message, range)
    }
}

fn source_error(
    source: &str,
    file: Option<PathBuf>,
    code: ErrorCode,
    message: &str,
    range: TextRange,
) -> Error {
    let start = to_usize(range.start()).min(source.len());
    let end = to_usize(range.end()).min(source.len());
    let position = LineIndex::new(source).source_position(source, start);
    Error {
        code,
        message: message.to_string(),
        file,
        line: position.line + 1,
        column: position.character + 1,
        span: Some(Span::new(start, end)),
        path: None,
        include_stack: Vec::new(),
        hint: None,
    }
}

fn child(node: &SyntaxNode, kind: SyntaxKind) -> Option<SyntaxNode> {
    node.children().find(|child| child.kind() == kind)
}

fn token(node: &SyntaxNode, kind: SyntaxKind) -> Option<crate::syntax::SyntaxToken> {
    node.descendants_with_tokens().find_map(|element| {
        let NodeOrToken::Token(token) = element else {
            return None;
        };
        (token.kind() == kind).then_some(token)
    })
}

fn is_value_kind(kind: SyntaxKind) -> bool {
    matches!(
        kind,
        SyntaxKind::Object
            | SyntaxKind::Array
            | SyntaxKind::StringValue
            | SyntaxKind::NumberValue
            | SyntaxKind::BoolValue
            | SyntaxKind::NullValue
            | SyntaxKind::Substitution
    )
}

fn span(node: &SyntaxNode) -> Span {
    Span::new(
        to_usize(node.text_range().start()),
        to_usize(node.text_range().end()),
    )
}

fn to_usize(size: rowan::TextSize) -> usize {
    u32::from(size) as usize
}

fn hex_value(ch: u8) -> Option<u32> {
    match ch {
        b'0'..=b'9' => Some((ch - b'0') as u32),
        b'a'..=b'f' => Some((ch - b'a' + 10) as u32),
        b'A'..=b'F' => Some((ch - b'A' + 10) as u32),
        _ => None,
    }
}
