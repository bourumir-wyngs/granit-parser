//! Fixed diagnostics share one precompressed stream. Edit the literals below,
//! then run `cargo regen-messages`. Compression runs only in the test harness.

use super::ErrorKind;
use core::fmt;
use lzss::{Lzss, LzssError, SliceReader, Write};

// Keep the encoder and decoder parameters together. The 2 KiB history window
// covers repeated phrases across messages. Only the encoder needs 4 KiB.
type Codec = Lzss<11, 5, 0x20, 2048, 4096>;
const PACKED: &[u8] = include_bytes!("messages.lzss");
pub(super) const FALLBACK: &str = "YAML parser error";

// Keep the same stream and offsets for every feature combination. A cfg on an
// entry guards references to ErrorKind only, never its place in the catalog.
macro_rules! fixed_messages {
    ($($(#[$attr:meta])* $kind:ident => $text:literal,)+) => {
        // Feature-gated entries still reserve their IDs when unavailable.
        #[cfg_attr(not(feature = "comments"), allow(dead_code))]
        #[repr(u8)]
        pub(super) enum Message {
            $($kind,)+
        }

        // A separate lookup lets the compiler emit a small table of byte IDs
        // instead of one branch per literal interleaved with formatting code.
        #[inline(never)]
        pub(super) fn lookup(kind: &ErrorKind) -> Option<Message> {
            match kind {
                $($(#[$attr])* ErrorKind::$kind => Some(Message::$kind),)+
                ErrorKind::InputIo { .. }
                | ErrorKind::InputDecoding { .. }
                | ErrorKind::InputByteLimitExceeded { .. }
                | ErrorKind::AnchorIdCollision { .. }
                | ErrorKind::Custom(_)
                | ErrorKind::UnexpectedCharacter { .. }
                | ErrorKind::DirectiveByteLimitExceeded { .. }
                | ErrorKind::TooManyReservedDirectiveParams { .. }
                | ErrorKind::MismatchedFlowCollectionEnd { .. }
                | ErrorKind::UnclosedFlowCollection { .. } => None,
            }
        }

        const LENGTHS: &[usize] = &[$($text.len(),)+];

        #[cfg(test)]
        const PLAIN: &str = concat!($($text,)+);

        #[cfg(test)]
        const CASES: &[(ErrorKind, &str)] = &[
            $($(#[$attr])* (ErrorKind::$kind, $text),)+
        ];
    };
}

fixed_messages! {
    #[cfg(feature = "comments")]
    TooManyComments => "too many buffered comments while looking ahead",
    UnexpectedEofFlowSequence => "unexpected EOF while parsing a flow sequence",
    UnexpectedEofFlowMapping => "unexpected EOF while parsing a flow mapping",
    UnexpectedEofImplicitFlowMapping => "unexpected EOF while parsing an implicit flow mapping",
    UnexpectedEofBlockSequence => "unexpected EOF while parsing a block sequence",
    UnexpectedEofBlockMapping => "unexpected EOF while parsing a block mapping",
    UnexpectedEof => "unexpected eof",
    ExpectedStreamStart => "did not find expected <stream-start>",
    DuplicateVersionDirective => "duplicate version directive",
    UnsupportedYamlMajorVersion => "unsupported YAML major version",
    DuplicateTagDirective => "the TAG directive must only be given at most once per handle in the same document",
    ExpectedDocumentStart => "did not find expected <document start>",
    MissingDocumentEndBeforeDirective => "missing explicit document end marker before directive",
    AnchorCountOverflow => "while parsing anchor, anchor count exceeded supported limit",
    UnknownAnchor => "while parsing node, found unknown anchor",
    ExpectedNodeContent => "while parsing a node, did not find expected node content",
    ExpectedBlockMappingKey => "while parsing a block mapping, did not find expected key",
    ExpectedFlowMappingSeparator => "while parsing a flow mapping, did not find expected ',' or '}'",
    ExpectedFlowSequenceSeparator => "while parsing a flow sequence, expected ',' or ']'",
    ExpectedBlockSequenceEntry => "while parsing a block collection, did not find expected '-' indicator",
    UndeclaredTagHandle => "the handle wasn't declared",
    MissingIncludeResolver => "No include resolver set for parser stack.",
    MultipleDocumentsUnsupported => "multiple documents not supported here",
    InputOffsetsWithoutSlice => "internal error: input advertised offsets but did not provide a slice",
    InputSlicingUnavailable => "internal error: input advertised slicing but did not provide a slice",
    ExpectedTagBang => "while scanning a tag, did not find expected '!'",
    ExpectedTagDirectiveBang => "while parsing a tag directive, did not find expected '!'",
    InvalidGlobalTagCharacter => "invalid global tag character",
    SimpleKeyExpected => "simple key expected ':'",
    InvalidSimpleKey => "simple key is no longer valid",
    InvalidDocumentEnd => "invalid content after document end marker",
    InvalidIndentation => "invalid indentation",
    BomInsideDocument => "a BOM must not appear inside a document",
    TabNotAllowed => "tabs disallowed in this context",
    TabInBlockIndentation => "tabs disallowed within this context (block indentation)",
    CommentInterceptedScalar => "comment intercepting the multiline text",
    ExpectedWhitespace => "expected whitespace",
    CommentNotSeparated => "comments must be separated from other tokens by whitespace",
    InvalidDirectiveTerminator => "while scanning a directive, did not find expected comment or line break",
    DirectiveDisallowed => "YAML directives are disallowed",
    MissingYamlVersionSeparator => "while scanning a YAML directive, did not find expected digit or '.' character",
    MissingDirectiveName => "while scanning a directive, could not find expected directive name",
    InvalidDirectiveName => "while scanning a directive, found unexpected non-alphabetical character",
    YamlVersionTooLong => "while scanning a YAML directive, found extremely long version number",
    MissingYamlVersion => "while scanning a YAML directive, did not find expected version number",
    InvalidTagDirectiveTerminator => "while scanning TAG, did not find expected whitespace or line break",
    InvalidTagTerminator => "while scanning a tag, did not find expected whitespace or line break",
    MissingTagUri => "while parsing a tag, did not find expected tag URI",
    UnclosedVerbatimTag => "while scanning a verbatim tag, did not find the expected '>'",
    InvalidTagEscape => "while parsing a tag, found an invalid escape sequence",
    InvalidTagUtf8LeadingByte => "while parsing a tag, found an incorrect leading UTF-8 byte",
    InvalidTagUtf8TrailingByte => "while parsing a tag, found an incorrect trailing UTF-8 byte",
    InvalidTagUtf8 => "while parsing a tag, found an invalid UTF-8 codepoint",
    MissingAnchorOrAliasName => "while scanning an anchor or alias, did not find expected alphabetic or numeric character",
    MisplacedFlowCollectionEnd => "misplaced bracket",
    RecursionLimitExceeded => "recursion limit exceeded",
    BlockEntryInFlowCollection => r#""-" is only valid inside a block"#,
    BlockSequenceEntryNotAllowed => "block sequence entries are not allowed in this context",
    InvalidBlockEntryWhitespace => "'-' must be followed by a valid YAML whitespace",
    ZeroBlockScalarIndent => "while scanning a block scalar, found an indentation indicator equal to 0",
    InvalidBlockScalarHeader => "while scanning a block scalar, did not find expected comment or line break",
    TabAtBlockScalarStart => "a tab cannot be used to indent a block scalar line",
    InvalidBlockScalarIndent => "wrongly indented line in block scalar",
    DocumentIndicatorInQuotedScalar => "while scanning a quoted scalar, found unexpected document indicator",
    UnclosedQuotedScalar => "unclosed quote",
    TabInIndentation => "tab cannot be used as indentation",
    InvalidQuotedScalarIndent => "invalid indentation in multiline quoted scalar",
    InvalidTrailingSingleQuotedScalar => "invalid trailing content after single-quoted scalar",
    InvalidTrailingDoubleQuotedScalar => "invalid trailing content after double-quoted scalar",
    UnknownQuotedScalarEscape => "while parsing a quoted scalar, found unknown escape character",
    InvalidQuotedScalarHexEscape => "while parsing a quoted scalar, did not find expected hexadecimal number",
    InvalidLowSurrogateHexEscape => "while parsing a quoted scalar, did not find expected hexadecimal number for low surrogate",
    InvalidLowSurrogate => "while parsing a quoted scalar, found invalid low surrogate",
    MissingLowSurrogate => "while parsing a quoted scalar, found high surrogate without following low surrogate",
    UnpairedLowSurrogate => "while parsing a quoted scalar, found unpaired low surrogate",
    InvalidUnicodeEscape => "while parsing a quoted scalar, found invalid Unicode character escape code",
    InvalidFlowScalarIndent => "invalid indentation in flow construct",
    PlainScalarStartsWithDashFlowIndicator => "plain scalar cannot start with '-' followed by ,[]{}",
    TabInPlainScalar => "while scanning a plain scalar, found a tab",
    UnexpectedEndOfPlainScalar => "unexpected end of plain scalar",
    MappingKeyNotAllowed => "mapping keys are not allowed in this context",
    FlowMappingValueAdjacentCollection => "':' may not precede any of `[{` in flow mapping",
    InvalidMappingValueWhitespace => "':' must be followed by a valid YAML whitespace",
    InvalidColonPlacement => "illegal placement of ':' indicator",
    MappingValueNotAllowed => "mapping values are not allowed in this context",
}

// Derive both the byte offsets and the largest output buffer at compile time.
// Only the compact index and compressed bytes are needed in the binary.
const OFFSETS: [u16; LENGTHS.len() + 1] = {
    let mut offsets = [0; LENGTHS.len() + 1];
    let mut i = 0;
    while i < LENGTHS.len() {
        let end = offsets[i] as usize + LENGTHS[i];
        assert!(LENGTHS[i] > 0 && end <= u16::MAX as usize);
        #[allow(clippy::cast_possible_truncation)]
        {
            offsets[i + 1] = end as u16;
        }
        i += 1;
    }
    offsets
};

const MAX_LEN: usize = {
    let mut max = 0;
    let mut i = 0;
    while i < LENGTHS.len() {
        if LENGTHS[i] > max {
            max = LENGTHS[i];
        }
        i += 1;
    }
    max
};

/// Retain just the selected range of the uncompressed stream.
struct Capture<'a> {
    /// Bytes before this message that the decoder needs for its history.
    skip: usize,
    /// Unwritten suffix of this message.
    remaining: &'a mut [u8],
}

/// The writer can stop the decoder as soon as the requested message is full.
struct Complete;

impl Write for Capture<'_> {
    type Output = ();
    type Error = Complete;

    fn write(&mut self, byte: u8) -> Result<(), Complete> {
        if self.skip != 0 {
            self.skip -= 1;
            return Ok(());
        }
        let (first, rest) = core::mem::take(&mut self.remaining)
            .split_first_mut()
            .ok_or(Complete)?;
        *first = byte;
        self.remaining = rest;
        if self.remaining.is_empty() {
            return Err(Complete);
        }
        Ok(())
    }

    fn finish(self) -> Result<(), Complete> {
        Ok(())
    }
}

impl Message {
    pub(super) fn write_to(self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Only a failure of the output writer may produce a formatting error.
        f.write_str(self.text(PACKED, &mut [0; MAX_LEN]))
    }

    /// Decode this entry from `packed` into `buf`, returning a static fallback
    /// if the entry is incomplete, too large for the buffer, or invalid UTF-8.
    fn text<'a>(self, packed: &[u8], buf: &'a mut [u8]) -> &'a str {
        let i = self as usize;
        let start = usize::from(OFFSETS[i]);
        let len = usize::from(OFFSETS[i + 1]) - start;
        let Some(message) = buf.get_mut(..len) else {
            return FALLBACK;
        };
        let capture = Capture {
            skip: start,
            remaining: message,
        };
        // SliceReader is infallible. Normal EOF means that the requested
        // message was incomplete, including for the final catalog entry.
        match Codec::decompress_stack(SliceReader::new(packed), capture) {
            Err(LzssError::WriteError(Complete)) => {
                core::str::from_utf8(message).unwrap_or(FALLBACK)
            }
            _ => FALLBACK,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Codec, ErrorKind, Message, SliceReader, CASES, MAX_LEN, OFFSETS, PACKED, PLAIN};
    use alloc::{string::ToString, vec, vec::Vec};
    use core::fmt::{self, Write as _};

    fn compress(input: &[u8]) -> Vec<u8> {
        // A literal takes nine bits. Back-references only reduce this bound.
        let mut packed = vec![0; (input.len() * 9).div_ceil(8)];
        let len =
            Codec::compress_stack(SliceReader::new(input), lzss::SliceWriter::new(&mut packed))
                .unwrap();
        packed.truncate(len);
        packed
    }

    #[test]
    fn precomputed_messages_are_current() {
        assert!(
            compress(PLAIN.as_bytes()) == PACKED,
            "run `cargo regen-messages` and commit src/error/messages.lzss"
        );
    }

    #[cfg(feature = "std")]
    #[test]
    #[ignore = "writes src/error/messages.lzss via cargo regen-messages"]
    fn regenerate() {
        std::fs::write("src/error/messages.lzss", compress(PLAIN.as_bytes())).unwrap();
    }

    #[test]
    fn incomplete_message_uses_fallback() {
        let end = usize::from(OFFSETS[Message::UnexpectedEof as usize + 1]);
        let truncated = compress(&PLAIN.as_bytes()[..end - 1]);
        assert_eq!(
            Message::UnexpectedEof.text(&truncated, &mut [0; MAX_LEN]),
            "YAML parser error"
        );
        assert_eq!(
            Message::UnexpectedEof.text(PACKED, &mut []),
            "YAML parser error"
        );
    }

    #[test]
    fn invalid_utf8_uses_fallback() {
        let mut plain = PLAIN.as_bytes().to_vec();
        plain[usize::from(OFFSETS[Message::UnexpectedEof as usize])] = 0xff;
        assert_eq!(
            Message::UnexpectedEof.text(&compress(&plain), &mut [0; MAX_LEN]),
            "YAML parser error"
        );
    }

    #[test]
    fn formatter_propagates_writer_errors() {
        struct Reject;

        impl fmt::Write for Reject {
            fn write_str(&mut self, _: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }

        assert!(write!(Reject, "{}", ErrorKind::UnexpectedEof).is_err());
    }

    #[test]
    fn late_message_can_be_followed_by_an_earlier_one() {
        // This pair crosses the history window. Neither depends on comments.
        assert_eq!(
            alloc::format!("{} / {}", ErrorKind::MappingValueNotAllowed, ErrorKind::UnexpectedEofFlowSequence),
            "mapping values are not allowed in this context / unexpected EOF while parsing a flow sequence"
        );
    }

    #[test]
    fn every_fixed_message_matches_its_literal() {
        for (kind, expected) in CASES {
            assert_eq!(kind.to_string(), *expected, "{kind:?}");
        }
    }
}
