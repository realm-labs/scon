use std::collections::HashSet;

use rowan::{GreenNode, GreenNodeBuilder, Language, TextRange, TextSize};

use crate::error::ErrorCode;
use crate::source::{self, Token, TokenKind};

#[allow(clippy::enum_variant_names)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(u16)]
/// Node and token kinds in the lossless SCON concrete syntax tree.
pub enum SyntaxKind {
    Root,
    Object,
    ObjectBody,
    Include,
    Field,
    ObjectSpread,
    Array,
    ArrayItem,
    ArraySpread,
    Path,
    PathSegment,
    Substitution,
    StringValue,
    NumberValue,
    BoolValue,
    NullValue,
    Error,

    Whitespace,
    Newline,
    Comment,
    Identifier,
    Number,
    IncludeKeyword,
    TrueKeyword,
    FalseKeyword,
    NullKeyword,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Equals,
    Comma,
    Dot,
    Dollar,
    Quote,
    StringContent,
    StringEscape,
    Unknown,
}

impl SyntaxKind {
    /// Returns whether this kind is whitespace or a comment.
    pub fn is_trivia(self) -> bool {
        matches!(self, Self::Whitespace | Self::Newline | Self::Comment)
    }

    /// Returns whether this kind represents a leaf token.
    pub fn is_token(self) -> bool {
        self >= Self::Whitespace
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
/// Rowan language marker for SCON syntax trees.
pub enum SconLanguage {}

impl Language for SconLanguage {
    type Kind = SyntaxKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> Self::Kind {
        assert!(raw.0 <= SyntaxKind::Unknown as u16);
        // SAFETY: SyntaxKind is repr(u16), contiguous, and bounded above.
        unsafe { std::mem::transmute::<u16, SyntaxKind>(raw.0) }
    }

    fn kind_to_raw(kind: Self::Kind) -> rowan::SyntaxKind {
        rowan::SyntaxKind(kind as u16)
    }
}

/// A node in a lossless SCON concrete syntax tree.
pub type SyntaxNode = rowan::SyntaxNode<SconLanguage>;
/// A token in a lossless SCON concrete syntax tree.
pub type SyntaxToken = rowan::SyntaxToken<SconLanguage>;

#[derive(Clone, Debug, Eq, PartialEq)]
/// A recoverable syntax error associated with a byte range.
pub struct SyntaxError {
    /// Stable SCON error category.
    pub code: ErrorCode,
    /// Human-readable diagnostic message.
    pub message: String,
    /// UTF-8 byte range in the original source.
    pub range: TextRange,
}

#[derive(Clone, Debug)]
/// Result of losslessly parsing SCON source.
pub struct SyntaxParse {
    green: GreenNode,
    errors: Vec<SyntaxError>,
    tokens: Vec<Token>,
}

impl SyntaxParse {
    /// Returns the root syntax node.
    pub fn syntax(&self) -> SyntaxNode {
        SyntaxNode::new_root(self.green.clone())
    }

    /// Returns all syntax errors in source order.
    pub fn errors(&self) -> &[SyntaxError] {
        &self.errors
    }

    pub(crate) fn source_tokens(&self) -> Vec<Token> {
        self.tokens.clone()
    }
}

/// Parses SCON into a lossless, error-tolerant Rowan syntax tree.
pub fn parse_syntax(source: &str) -> SyntaxParse {
    SyntaxParser::new(source).parse()
}

struct SyntaxParser<'a> {
    source: &'a str,
    tokens: Vec<Token>,
    pos: usize,
    builder: GreenNodeBuilder<'static>,
    errors: Vec<SyntaxError>,
    invalid_tokens: HashSet<usize>,
}

impl<'a> SyntaxParser<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            tokens: source::collect_tokens(source),
            pos: 0,
            builder: GreenNodeBuilder::new(),
            errors: Vec::new(),
            invalid_tokens: HashSet::new(),
        }
    }

    fn parse(mut self) -> SyntaxParse {
        self.validate_lexemes();
        self.start(SyntaxKind::Root);
        self.eat_trivia();
        if self.at(SyntaxKind::LeftBrace) {
            self.parse_object();
        } else if self
            .current()
            .is_some_and(|kind| matches!(kind, SyntaxKind::LeftBracket | SyntaxKind::Number))
        {
            self.error_with_code(
                ErrorCode::InvalidRootType,
                "SCON document root must be an object",
            );
            while !self.eof() {
                self.bump();
            }
        } else {
            self.parse_object_body(None);
        }
        self.eat_trivia();
        while !self.eof() {
            self.error_and_bump("unexpected token after document");
        }
        self.finish();
        self.errors.sort_by_key(|error| {
            (
                error.range.start(),
                usize::from(error.code != ErrorCode::InvalidRootType),
            )
        });
        SyntaxParse {
            green: self.builder.finish(),
            errors: self.errors,
            tokens: self.tokens,
        }
    }

    fn validate_lexemes(&mut self) {
        for (token_index, token) in self.tokens.iter().enumerate() {
            if matches!(token.kind, TokenKind::String) {
                if let Some((code, message, start, end)) =
                    validate_string_token(self.source, token.span.start_byte, token.span.end_byte)
                {
                    self.errors.push(SyntaxError {
                        code,
                        message: message.to_string(),
                        range: text_range(start, end),
                    });
                    self.invalid_tokens.insert(token_index);
                }
                continue;
            }
            if matches!(token.kind, TokenKind::Number) {
                let text = &self.source[token.span.start_byte..token.span.end_byte];
                if let Some(message) = validate_number_token(text) {
                    self.errors.push(SyntaxError {
                        code: ErrorCode::InvalidNumber,
                        message: message.to_string(),
                        range: text_range(token.span.start_byte, token.span.end_byte),
                    });
                    self.invalid_tokens.insert(token_index);
                }
                continue;
            }
            if !matches!(token.kind, TokenKind::Unknown) {
                continue;
            }
            let text = &self.source[token.span.start_byte..token.span.end_byte];
            let Some(ch) = text.chars().next() else {
                continue;
            };
            let (code, message) = if ch == '\r' {
                (ErrorCode::InvalidCharacter, "standalone CR is invalid")
            } else if ch.is_whitespace() {
                (
                    ErrorCode::InvalidWhitespace,
                    "invalid Unicode whitespace character",
                )
            } else {
                continue;
            };
            self.errors.push(SyntaxError {
                code,
                message: message.to_string(),
                range: text_range(token.span.start_byte, token.span.end_byte),
            });
            self.invalid_tokens.insert(token_index);
        }
    }

    fn parse_object(&mut self) {
        self.start(SyntaxKind::Object);
        self.bump();
        self.parse_object_body(Some(SyntaxKind::RightBrace));
        if self.at(SyntaxKind::RightBrace) {
            self.bump();
        } else {
            self.error("expected '}'");
        }
        self.finish();
    }

    fn parse_object_body(&mut self, terminator: Option<SyntaxKind>) {
        self.start(SyntaxKind::ObjectBody);
        let mut locals_seen = false;
        loop {
            self.eat_trivia();
            if self.eof() || terminator.is_some_and(|kind| self.at(kind)) {
                break;
            }
            let start = self.pos;
            if self.at_ellipsis() {
                if locals_seen {
                    self.error_with_code(
                        ErrorCode::InvalidSpread,
                        "object spread must appear before local members",
                    );
                }
                self.parse_object_spread();
            } else if self.at_include_directive() {
                locals_seen = true;
                self.parse_include();
            } else {
                locals_seen = true;
                self.parse_field();
            }
            if self.pos == start {
                self.error_and_bump("expected object member");
            }

            let separated_by_newline = self.eat_trivia();
            if self.at(SyntaxKind::Comma) {
                self.bump();
                continue;
            }
            if self.eof() || terminator.is_some_and(|kind| self.at(kind)) {
                break;
            }
            if !separated_by_newline {
                self.error("object members must be separated by newline or comma");
            }
        }
        self.finish();
    }

    fn parse_include(&mut self) {
        self.start(SyntaxKind::Include);
        self.bump();
        self.eat_inline_whitespace();
        if self.at(SyntaxKind::StringValue) {
            self.parse_string(false);
        } else {
            self.error("expected literal include path");
        }
        self.finish();
    }

    fn parse_field(&mut self) {
        self.start(SyntaxKind::Field);
        self.parse_path();
        self.eat_inline_whitespace();
        if self.at(SyntaxKind::Equals) {
            self.bump();
            self.eat_inline_whitespace();
            self.parse_value();
        } else if self.at(SyntaxKind::LeftBrace) {
            self.parse_object();
        } else {
            self.error("expected '=' or object shorthand after path");
        }
        self.finish();
    }

    fn parse_object_spread(&mut self) {
        self.start(SyntaxKind::ObjectSpread);
        self.bump_ellipsis();
        self.eat_inline_whitespace();
        self.parse_substitution();
        self.finish();
    }

    fn parse_value(&mut self) {
        match self.current() {
            Some(SyntaxKind::LeftBrace) => self.parse_object(),
            Some(SyntaxKind::LeftBracket) => self.parse_array(),
            Some(SyntaxKind::StringValue) => self.parse_string(true),
            Some(SyntaxKind::Number) => self.wrap_token(SyntaxKind::NumberValue),
            Some(SyntaxKind::TrueKeyword | SyntaxKind::FalseKeyword) => {
                self.wrap_token(SyntaxKind::BoolValue);
            }
            Some(SyntaxKind::NullKeyword) => self.wrap_token(SyntaxKind::NullValue),
            Some(SyntaxKind::Dollar) if self.nth(1) == Some(SyntaxKind::LeftBrace) => {
                self.parse_substitution();
            }
            _ => self.error_and_bump("expected value"),
        }
    }

    fn parse_array(&mut self) {
        self.start(SyntaxKind::Array);
        self.bump();
        loop {
            self.eat_trivia();
            if self.eof() {
                self.error("expected ']'");
                break;
            }
            if self.at(SyntaxKind::RightBracket) {
                self.bump();
                break;
            }

            self.start(SyntaxKind::ArrayItem);
            if self.at_ellipsis() {
                self.start(SyntaxKind::ArraySpread);
                self.bump_ellipsis();
                self.eat_inline_whitespace();
                self.parse_substitution();
                self.finish();
            } else {
                self.parse_value();
            }
            self.finish();

            self.eat_trivia();
            if self.at(SyntaxKind::Comma) {
                self.bump();
            } else if !self.at(SyntaxKind::RightBracket) {
                self.error("array elements must be separated by commas");
                if !self.can_start_value() && !self.at_ellipsis() {
                    self.error_and_bump("unexpected token in array");
                }
            }
        }
        self.finish();
    }

    fn parse_substitution(&mut self) {
        self.start(SyntaxKind::Substitution);
        if self.at(SyntaxKind::Dollar) {
            self.bump();
        } else {
            self.error("expected '$'");
        }
        if self.at(SyntaxKind::LeftBrace) {
            self.bump();
        } else {
            self.error("expected '{'");
        }
        self.parse_path();
        if self.at(SyntaxKind::RightBrace) {
            self.bump();
        } else {
            self.error("expected '}'");
        }
        self.finish();
    }

    fn parse_path(&mut self) {
        self.start(SyntaxKind::Path);
        self.parse_path_segment();
        while self.at(SyntaxKind::Dot) && !self.at_ellipsis() {
            self.bump();
            self.parse_path_segment();
        }
        self.finish();
    }

    fn parse_path_segment(&mut self) {
        self.start(SyntaxKind::PathSegment);
        match self.current() {
            Some(SyntaxKind::Identifier) => self.bump(),
            Some(SyntaxKind::StringValue) => self.parse_string(false),
            Some(
                SyntaxKind::IncludeKeyword
                | SyntaxKind::TrueKeyword
                | SyntaxKind::FalseKeyword
                | SyntaxKind::NullKeyword,
            ) => {
                self.error("reserved word must be quoted when used as a path segment");
                self.bump();
            }
            _ => self.error_and_bump("expected path segment"),
        }
        self.finish();
    }

    fn at_include_directive(&self) -> bool {
        if !self.at(SyntaxKind::IncludeKeyword) {
            return false;
        }
        let mut index = self.pos + 1;
        let mut saw_whitespace = false;
        while self.kind_at(index) == Some(SyntaxKind::Whitespace) {
            saw_whitespace = true;
            index += 1;
        }
        saw_whitespace && self.kind_at(index) == Some(SyntaxKind::StringValue)
    }

    fn can_start_value(&self) -> bool {
        matches!(
            self.current(),
            Some(
                SyntaxKind::LeftBrace
                    | SyntaxKind::LeftBracket
                    | SyntaxKind::StringValue
                    | SyntaxKind::Number
                    | SyntaxKind::TrueKeyword
                    | SyntaxKind::FalseKeyword
                    | SyntaxKind::NullKeyword
                    | SyntaxKind::Dollar
            )
        )
    }

    fn at_ellipsis(&self) -> bool {
        self.at(SyntaxKind::Dot)
            && self.nth(1) == Some(SyntaxKind::Dot)
            && self.nth(2) == Some(SyntaxKind::Dot)
            && self.tokens[self.pos].span.end_byte == self.tokens[self.pos + 1].span.start_byte
            && self.tokens[self.pos + 1].span.end_byte == self.tokens[self.pos + 2].span.start_byte
    }

    fn bump_ellipsis(&mut self) {
        for _ in 0..3 {
            self.bump();
        }
    }

    fn eat_trivia(&mut self) -> bool {
        let mut saw_newline = false;
        while self.current().is_some_and(SyntaxKind::is_trivia) {
            saw_newline |= self.at(SyntaxKind::Newline);
            self.bump();
        }
        saw_newline
    }

    fn eat_inline_whitespace(&mut self) {
        while self.at(SyntaxKind::Whitespace) {
            self.bump();
        }
    }

    fn parse_string(&mut self, allow_interpolation: bool) {
        let token = &self.tokens[self.pos];
        let start = token.span.start_byte;
        let end = token.span.end_byte;
        self.start(SyntaxKind::StringValue);
        let invalid = self.invalid_tokens.contains(&self.pos);
        if invalid {
            self.start(SyntaxKind::Error);
        }
        self.emit_string_range(start, end, allow_interpolation);
        if invalid {
            self.finish();
        }
        self.finish();
        self.pos += 1;
    }

    fn emit_string_range(&mut self, start: usize, end: usize, allow_interpolation: bool) {
        let bytes = self.source.as_bytes();
        if bytes.get(start) != Some(&b'"') {
            self.emit_error_slice(
                ErrorCode::UnterminatedString,
                "unterminated string",
                start,
                end,
                SyntaxKind::StringContent,
            );
            return;
        }
        self.emit_token(SyntaxKind::Quote, start, start + 1);
        let mut cursor = start + 1;
        let mut content_start = cursor;
        while cursor < end {
            match bytes[cursor] {
                b'"' => {
                    self.emit_content(content_start, cursor);
                    self.emit_token(SyntaxKind::Quote, cursor, cursor + 1);
                    if cursor + 1 < end {
                        self.emit_error_slice(
                            ErrorCode::UnexpectedToken,
                            "unexpected content after string",
                            cursor + 1,
                            end,
                            SyntaxKind::StringContent,
                        );
                    }
                    return;
                }
                b'\\' => {
                    self.emit_content(content_start, cursor);
                    let escape_end = if bytes.get(cursor + 1) == Some(&b'u') {
                        (cursor + 6).min(end)
                    } else {
                        (cursor + 2).min(end)
                    };
                    self.emit_token(SyntaxKind::StringEscape, cursor, escape_end);
                    cursor = escape_end;
                    content_start = cursor;
                }
                b'$' if bytes.get(cursor + 1) == Some(&b'{') => {
                    self.emit_content(content_start, cursor);
                    if !allow_interpolation {
                        self.record_error_range(
                            ErrorCode::UnexpectedToken,
                            "interpolation is not allowed here",
                            cursor,
                            cursor + 2,
                        );
                        self.start(SyntaxKind::Error);
                        cursor = self.emit_string_substitution(cursor, end);
                        self.finish();
                    } else {
                        cursor = self.emit_string_substitution(cursor, end);
                    }
                    content_start = cursor;
                }
                _ => {
                    cursor += self.source[cursor..]
                        .chars()
                        .next()
                        .map_or(1, char::len_utf8);
                }
            }
        }
        self.emit_content(content_start, end);
    }

    fn emit_string_substitution(&mut self, start: usize, end: usize) -> usize {
        let bytes = self.source.as_bytes();
        self.start(SyntaxKind::Substitution);
        self.emit_token(SyntaxKind::Dollar, start, start + 1);
        self.emit_token(SyntaxKind::LeftBrace, start + 1, start + 2);
        let mut cursor = start + 2;
        self.start(SyntaxKind::Path);
        let mut expect_segment = true;
        while cursor < end && bytes.get(cursor) != Some(&b'}') {
            if !expect_segment {
                if bytes.get(cursor) == Some(&b'.') {
                    self.emit_token(SyntaxKind::Dot, cursor, cursor + 1);
                    cursor += 1;
                    expect_segment = true;
                    continue;
                }
                break;
            }

            self.start(SyntaxKind::PathSegment);
            match bytes.get(cursor).copied() {
                Some(ch) if source::is_ident_start(ch) => {
                    let segment_start = cursor;
                    cursor += 1;
                    while bytes
                        .get(cursor)
                        .is_some_and(|ch| source::is_ident_continue(*ch))
                    {
                        cursor += 1;
                    }
                    let text = &self.source[segment_start..cursor];
                    if matches!(text, "include" | "true" | "false" | "null") {
                        self.record_error_range(
                            ErrorCode::UnexpectedToken,
                            "reserved word must be quoted when used as a path segment",
                            segment_start,
                            cursor,
                        );
                    }
                    self.emit_token(SyntaxKind::Identifier, segment_start, cursor);
                }
                Some(b'"') => {
                    let segment_end = quoted_string_end(self.source, cursor, end);
                    self.start(SyntaxKind::StringValue);
                    self.emit_string_range(cursor, segment_end, false);
                    self.finish();
                    cursor = segment_end;
                }
                _ => {
                    self.record_error_range(
                        ErrorCode::UnexpectedToken,
                        "expected path segment",
                        cursor,
                        cursor,
                    );
                }
            }
            self.finish();
            expect_segment = false;
        }
        if expect_segment {
            self.record_error_range(
                ErrorCode::UnexpectedToken,
                "expected path segment",
                cursor,
                cursor,
            );
        }
        self.finish();
        if bytes.get(cursor) == Some(&b'}') {
            self.emit_token(SyntaxKind::RightBrace, cursor, cursor + 1);
            cursor += 1;
        } else {
            self.record_error_range(ErrorCode::UnexpectedToken, "expected '}'", cursor, cursor);
        }
        self.finish();
        cursor
    }

    fn emit_content(&mut self, start: usize, end: usize) {
        if start < end {
            self.emit_token(SyntaxKind::StringContent, start, end);
        }
    }

    fn emit_error_slice(
        &mut self,
        code: ErrorCode,
        message: &str,
        start: usize,
        end: usize,
        kind: SyntaxKind,
    ) {
        self.record_error_range(code, message, start, end);
        self.start(SyntaxKind::Error);
        self.emit_token(kind, start, end);
        self.finish();
    }

    fn emit_token(&mut self, kind: SyntaxKind, start: usize, end: usize) {
        self.builder
            .token(SconLanguage::kind_to_raw(kind), &self.source[start..end]);
    }

    fn record_error_range(&mut self, code: ErrorCode, message: &str, start: usize, end: usize) {
        self.errors.push(SyntaxError {
            code,
            message: message.to_string(),
            range: text_range(start, end),
        });
    }

    fn wrap_token(&mut self, kind: SyntaxKind) {
        self.start(kind);
        self.bump();
        self.finish();
    }

    fn error_and_bump(&mut self, message: &str) {
        self.record_error(ErrorCode::UnexpectedToken, message);
        self.start(SyntaxKind::Error);
        if self.eof() {
            self.finish();
            return;
        }
        self.bump();
        self.finish();
    }

    fn error(&mut self, message: &str) {
        self.error_with_code(ErrorCode::UnexpectedToken, message);
    }

    fn error_with_code(&mut self, code: ErrorCode, message: &str) {
        self.record_error(code, message);
        self.start(SyntaxKind::Error);
        self.finish();
    }

    fn record_error(&mut self, code: ErrorCode, message: &str) {
        let range = self
            .tokens
            .get(self.pos)
            .map(|token| text_range(token.span.start_byte, token.span.end_byte))
            .unwrap_or_else(|| {
                let end = TextSize::of(self.source);
                TextRange::empty(end)
            });
        self.errors.push(SyntaxError {
            code,
            message: message.to_string(),
            range,
        });
    }

    fn start(&mut self, kind: SyntaxKind) {
        self.builder.start_node(SconLanguage::kind_to_raw(kind));
    }

    fn finish(&mut self) {
        self.builder.finish_node();
    }

    fn bump(&mut self) {
        let token = &self.tokens[self.pos];
        let kind = syntax_kind(self.source, token);
        let text = &self.source[token.span.start_byte..token.span.end_byte];
        let invalid = self.invalid_tokens.contains(&self.pos);
        if invalid {
            self.start(SyntaxKind::Error);
        }
        self.builder.token(SconLanguage::kind_to_raw(kind), text);
        if invalid {
            self.finish();
        }
        self.pos += 1;
    }

    fn current(&self) -> Option<SyntaxKind> {
        self.kind_at(self.pos)
    }

    fn nth(&self, offset: usize) -> Option<SyntaxKind> {
        self.kind_at(self.pos + offset)
    }

    fn kind_at(&self, index: usize) -> Option<SyntaxKind> {
        self.tokens
            .get(index)
            .map(|token| syntax_kind(self.source, token))
    }

    fn at(&self, kind: SyntaxKind) -> bool {
        self.current() == Some(kind)
    }

    fn eof(&self) -> bool {
        self.pos == self.tokens.len()
    }
}

fn syntax_kind(source: &str, token: &Token) -> SyntaxKind {
    match token.kind {
        TokenKind::Whitespace => SyntaxKind::Whitespace,
        TokenKind::Newline => SyntaxKind::Newline,
        TokenKind::Comment(_) => SyntaxKind::Comment,
        TokenKind::Identifier => SyntaxKind::Identifier,
        TokenKind::String => SyntaxKind::StringValue,
        TokenKind::Number => SyntaxKind::Number,
        TokenKind::Keyword => match &source[token.span.start_byte..token.span.end_byte] {
            "include" => SyntaxKind::IncludeKeyword,
            "true" => SyntaxKind::TrueKeyword,
            "false" => SyntaxKind::FalseKeyword,
            "null" => SyntaxKind::NullKeyword,
            _ => SyntaxKind::Unknown,
        },
        TokenKind::Punctuation => match &source[token.span.start_byte..token.span.end_byte] {
            "{" => SyntaxKind::LeftBrace,
            "}" => SyntaxKind::RightBrace,
            "[" => SyntaxKind::LeftBracket,
            "]" => SyntaxKind::RightBracket,
            "=" => SyntaxKind::Equals,
            "," => SyntaxKind::Comma,
            "." => SyntaxKind::Dot,
            "$" => SyntaxKind::Dollar,
            _ => SyntaxKind::Unknown,
        },
        TokenKind::Unknown => SyntaxKind::Unknown,
    }
}

fn text_range(start: usize, end: usize) -> TextRange {
    TextRange::new(text_size(start), text_size(end))
}

fn text_size(byte: usize) -> TextSize {
    TextSize::from(u32::try_from(byte).unwrap_or(u32::MAX))
}

fn quoted_string_end(source: &str, start: usize, limit: usize) -> usize {
    let bytes = source.as_bytes();
    let mut cursor = start + 1;
    while cursor < limit {
        match bytes[cursor] {
            b'\\' => cursor = (cursor + 2).min(limit),
            b'"' => return cursor + 1,
            b'\n' | b'\r' => return cursor,
            _ => {
                cursor += source[cursor..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    limit
}

fn validate_string_token(
    source: &str,
    start: usize,
    end: usize,
) -> Option<(ErrorCode, &'static str, usize, usize)> {
    let bytes = source.as_bytes();
    let mut index = start + 1;
    while index < end {
        match bytes[index] {
            b'"' => {
                return (index + 1 != end).then_some((
                    ErrorCode::UnexpectedToken,
                    "unexpected content after string",
                    index + 1,
                    end,
                ));
            }
            b'\\' => {
                index = match validate_escape(bytes, index, end) {
                    Ok(index) => index,
                    Err(error) => return Some(error),
                };
            }
            b'$' if bytes.get(index + 1) == Some(&b'{') => {
                index += 2;
                while index < end && bytes.get(index) != Some(&b'}') {
                    if bytes.get(index) == Some(&b'"') {
                        index = match validate_quoted_path_string(source, index, end) {
                            Ok(index) => index,
                            Err(error) => return Some(error),
                        };
                    } else {
                        index += source[index..].chars().next().map_or(1, char::len_utf8);
                    }
                }
                if bytes.get(index) == Some(&b'}') {
                    index += 1;
                }
            }
            b'\n' => {
                return Some((
                    ErrorCode::UnterminatedString,
                    "multiline strings are not supported",
                    index,
                    index + 1,
                ));
            }
            b'\r' => {
                let is_crlf = bytes.get(index + 1) == Some(&b'\n');
                return Some((
                    if is_crlf {
                        ErrorCode::UnterminatedString
                    } else {
                        ErrorCode::InvalidCharacter
                    },
                    if is_crlf {
                        "multiline strings are not supported"
                    } else {
                        "standalone CR is invalid"
                    },
                    index,
                    index + 1,
                ));
            }
            0x00..=0x1f => {
                return Some((
                    ErrorCode::InvalidCharacter,
                    "control character in string",
                    index,
                    index + 1,
                ));
            }
            _ => {
                index += source[index..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    Some((
        ErrorCode::UnterminatedString,
        "unterminated string",
        end,
        end,
    ))
}

fn validate_quoted_path_string(
    source: &str,
    start: usize,
    limit: usize,
) -> std::result::Result<usize, (ErrorCode, &'static str, usize, usize)> {
    let bytes = source.as_bytes();
    let mut index = start + 1;
    while index < limit {
        match bytes[index] {
            b'"' => return Ok(index + 1),
            b'\\' => index = validate_escape(bytes, index, limit)?,
            b'\n' | b'\r' => {
                return Err((
                    ErrorCode::UnterminatedString,
                    "multiline strings are not supported",
                    index,
                    index + 1,
                ));
            }
            0x00..=0x1f => {
                return Err((
                    ErrorCode::InvalidCharacter,
                    "control character in string",
                    index,
                    index + 1,
                ));
            }
            _ => {
                index += source[index..].chars().next().map_or(1, char::len_utf8);
            }
        }
    }
    Err((
        ErrorCode::UnterminatedString,
        "unterminated quoted path segment",
        limit,
        limit,
    ))
}

fn validate_escape(
    bytes: &[u8],
    start: usize,
    limit: usize,
) -> std::result::Result<usize, (ErrorCode, &'static str, usize, usize)> {
    let escaped = start + 1;
    match bytes.get(escaped).copied() {
        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' | b'$') => Ok(escaped + 1),
        Some(b'u') => {
            let mut index = escaped + 1;
            let mut value = 0u32;
            for _ in 0..4 {
                let Some(hex) = bytes.get(index).copied().and_then(hex_value) else {
                    return Err((
                        ErrorCode::InvalidEscape,
                        "invalid unicode escape",
                        start,
                        (index + 1).min(limit),
                    ));
                };
                value = value * 16 + hex;
                index += 1;
            }
            if char::from_u32(value).is_none() {
                return Err((
                    ErrorCode::InvalidEscape,
                    "invalid unicode scalar value",
                    start,
                    index,
                ));
            }
            Ok(index)
        }
        _ => Err((
            ErrorCode::InvalidEscape,
            "invalid string escape",
            start,
            (escaped + 1).min(limit),
        )),
    }
}

fn validate_number_token(raw: &str) -> Option<&'static str> {
    let bytes = raw.as_bytes();
    let mut index = usize::from(bytes.first() == Some(&b'-'));
    match bytes.get(index) {
        Some(b'0') => {
            index += 1;
            if bytes.get(index).is_some_and(u8::is_ascii_digit) {
                return Some("leading zeroes are invalid");
            }
        }
        Some(b'1'..=b'9') => {
            index += 1;
            while bytes.get(index).is_some_and(u8::is_ascii_digit) {
                index += 1;
            }
        }
        _ => return Some("invalid number"),
    }
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        if !bytes.get(index).is_some_and(u8::is_ascii_digit) {
            return Some("fraction requires digits");
        }
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;
        if matches!(bytes.get(index), Some(b'+' | b'-')) {
            index += 1;
        }
        if !bytes.get(index).is_some_and(u8::is_ascii_digit) {
            return Some("exponent requires digits");
        }
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    (index != bytes.len()).then_some("invalid number")
}

fn hex_value(ch: u8) -> Option<u32> {
    match ch {
        b'0'..=b'9' => Some((ch - b'0') as u32),
        b'a'..=b'f' => Some((ch - b'a' + 10) as u32),
        b'A'..=b'F' => Some((ch - b'A' + 10) as u32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lossless_tree_reconstructs_source() {
        let source = "# leading\n\ndefaults { // inline\n  host = \"127.0.0.1\"\n}\nitems = [1, ...${extra}]\n";
        let parsed = parse_syntax(source);

        assert!(parsed.errors().is_empty(), "{:?}", parsed.errors());
        assert_eq!(parsed.syntax().to_string(), source);
        assert!(
            parsed
                .syntax()
                .descendants()
                .any(|node| node.kind() == SyntaxKind::Field)
        );
        assert!(
            parsed
                .syntax()
                .descendants()
                .any(|node| node.kind() == SyntaxKind::ArraySpread)
        );
    }

    #[test]
    fn malformed_source_remains_lossless_and_has_error_nodes() {
        let source = "server {\n  host =\n  ports = [8080,,]\n";
        let parsed = parse_syntax(source);

        assert_eq!(parsed.syntax().to_string(), source);
        assert!(!parsed.errors().is_empty());
        assert!(
            parsed
                .syntax()
                .descendants()
                .any(|node| node.kind() == SyntaxKind::Error)
        );
    }

    #[test]
    fn invalid_lexemes_are_reported_in_the_lossless_tree() {
        for (source, code) in [
            ("value = 01", ErrorCode::InvalidNumber),
            (r#"value = "\q""#, ErrorCode::InvalidEscape),
            ("value = \u{00a0}1", ErrorCode::InvalidWhitespace),
        ] {
            let parsed = parse_syntax(source);

            assert_eq!(parsed.syntax().to_string(), source);
            assert_eq!(parsed.errors()[0].code, code);
            assert!(
                parsed
                    .syntax()
                    .descendants()
                    .any(|node| node.kind() == SyntaxKind::Error),
                "missing error node for {source:?}"
            );
        }
    }
}
