#![allow(dead_code)]

use granit_parser::{Event, ScalarStyle, Span, Token, TokenType};

/// Compare source metadata omitted by output equality.
pub fn assert_parser_details_eq(left: &[(Event<'_>, Span)], right: &[(Event<'_>, Span)]) {
    assert_eq!(left.len(), right.len());
    for ((left, _), (right, _)) in left.iter().zip(right) {
        assert_event_details_eq(left, right);
    }
}

/// Compare source metadata omitted by output equality.
#[track_caller]
pub fn assert_event_details_eq(left: &Event<'_>, right: &Event<'_>) {
    assert_event_details_eq_with_context(left, right, format_args!(""));
}

/// Compare event metadata while retaining the caller's failure context.
///
/// * `left`: Actual event.
/// * `right`: Expected event, including any enabled metadata.
/// * `context`: Additional diagnostic text, such as the input and event index.
///
/// Returns `()` on success; panics with the context on a metadata mismatch.
#[track_caller]
pub fn assert_event_details_eq_with_context(
    left: &Event<'_>,
    right: &Event<'_>,
    context: core::fmt::Arguments<'_>,
) {
    if let (Event::Scalar { style: left, .. }, Event::Scalar { style: right, .. }) = (left, right) {
        assert_scalar_details_eq(*left, *right, context);
    }
    #[cfg(feature = "extended_details")]
    if let (
        Event::DocumentEnd { explicit: left, .. },
        Event::DocumentEnd {
            explicit: right, ..
        },
    ) = (left, right)
    {
        assert_eq!(left, right, "document-end markers differ: {context}");
    }
}

/// Compare source metadata omitted by output equality.
pub fn assert_scanner_details_eq(left: &[Token<'_>], right: &[Token<'_>]) {
    assert_eq!(left.len(), right.len());
    for (left, right) in left.iter().zip(right) {
        if let (TokenType::Scalar { style: left, .. }, TokenType::Scalar { style: right, .. }) =
            (left.token_type(), right.token_type())
        {
            assert_scalar_details_eq(*left, *right, format_args!(""));
        }
    }
}

#[track_caller]
/// Check scalar metadata; `left` is actual, `right` is expected, and `context` describes
/// the input. Returns `()` on success or panics with the context on a mismatch.
fn assert_scalar_details_eq(
    left: ScalarStyle,
    right: ScalarStyle,
    context: core::fmt::Arguments<'_>,
) {
    assert_eq!(
        left.is_omitted(),
        right.is_omitted(),
        "omitted-node flags differ: {context}"
    );
    #[cfg(feature = "extended_details")]
    assert_eq!(
        left.block_syntax(),
        right.block_syntax(),
        "block-scalar syntax differs: {context}"
    );
}
