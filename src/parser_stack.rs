use crate::{
    error::{ErrorKind, ScanError},
    input::{str::StrInput, BorrowedInput, BufferedInput},
    parser::{Event, ParseResult, Parser, ParserTrait, SpannedEventReceiver},
    scanner::Span,
    Options,
};
use alloc::{borrow::Cow, boxed::Box, string::String, vec::Vec};

/// An opaque source key supplied by a caller of [`ParserStack`].
///
/// The parser does not interpret this value or assign meaning to equal source names.
/// Callers can use different keys for separate inclusions of the same named source.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct SourceId(pub u64);

/// A value together with the source that produced it.
///
/// Sources pushed without an explicit key have `source_id: None`. On an error,
/// the key still identifies the failing source even if its parser has been popped.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Sourced<T> {
    /// The caller-supplied source key, if any.
    pub source_id: Option<SourceId>,
    /// The event, parse result, or error associated with the source.
    pub value: T,
}

/// A lightweight parser that replays a pre-collected event stream.
pub struct ReplayParser<'input> {
    events: alloc::vec::IntoIter<(Event<'input>, Span)>,
    anchor_offset: usize,
    at_document_end: bool,
}

impl<'input> ReplayParser<'input> {
    /// Replay `events` with their recorded anchor IDs and start the counter at `anchor_offset`.
    ///
    /// The counter advances as anchored events are consumed. If another parser may be pushed
    /// during replay, pass the recording parser's [`Parser::anchor_offset`] after collecting
    /// the events to reserve the IDs in unread events as well.
    #[must_use]
    pub fn new(events: Vec<(Event<'input>, Span)>, anchor_offset: usize) -> Self {
        Self {
            events: events.into_iter(),
            anchor_offset,
            at_document_end: false,
        }
    }

    /// Return the next anchor ID that should be assigned after replayed events.
    #[must_use]
    pub fn anchor_offset(&self) -> usize {
        self.anchor_offset
    }

    /// Set the next anchor ID that should be assigned after replayed events.
    pub fn set_anchor_offset(&mut self, offset: usize) {
        self.anchor_offset = offset;
    }

    fn advance_anchor_offset(&mut self, event: &Event<'input>) {
        if let Some(anchor_id) = event.anchor_id() {
            self.anchor_offset = self.anchor_offset.max(anchor_id.saturating_add(1));
        }
    }

    fn proceed_next_document(&mut self) -> bool {
        // Like a live parser, skip the first document even if no events have been read.
        while !self.at_document_end {
            match self.events.as_slice().first() {
                None | Some((Event::StreamEnd, _)) => return false,
                Some(_) => {
                    self.next_event();
                }
            }
        }

        // Look past comments without consuming them. At EOF repeated calls must
        // leave both the trailing comments and the stream end available.
        let has_next = self
            .events
            .as_slice()
            .iter()
            .take_while(|(event, _)| !matches!(event, Event::StreamEnd))
            .any(|(event, _)| matches!(event, Event::DocumentStart { .. }));
        self.at_document_end = !has_next;
        has_next
    }
}

impl<'input> ParserTrait<'input> for ReplayParser<'input> {
    fn peek(&mut self) -> Option<Result<&(Event<'input>, Span), ScanError>> {
        self.events.as_slice().first().map(Ok)
    }

    fn next_event(&mut self) -> Option<ParseResult<'input>> {
        let event = self.events.next()?;
        match event.0 {
            Event::DocumentStart { .. } => self.at_document_end = false,
            Event::DocumentEnd { .. } => self.at_document_end = true,
            _ => {}
        }
        self.advance_anchor_offset(&event.0);
        Some(Ok(event))
    }

    fn load<R: SpannedEventReceiver<'input>>(
        &mut self,
        recv: &mut R,
        multi: bool,
    ) -> Result<(), ScanError> {
        while let Some(res) = self.next_event() {
            let (ev, span) = res?;
            let is_doc_end = matches!(ev, Event::DocumentEnd { .. });
            let is_stream_end = matches!(ev, Event::StreamEnd);
            recv.on_event(ev, span);
            if is_stream_end {
                break;
            }
            if !multi && is_doc_end {
                break;
            }
        }
        Ok(())
    }
}

impl<'input> Iterator for ReplayParser<'input> {
    type Item = ParseResult<'input>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_event()
    }
}

impl core::iter::FusedIterator for ReplayParser<'_> {}

/// A wrapper for different types of parsers.
enum AnyParser<'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    /// A parser over borrowed string input.
    String {
        /// Parser currently producing events for this stack entry.
        parser: Parser<'input, StrInput<'input>>,
        /// Human-readable source name returned by [`ParserStack::stack`].
        name: String,
        /// Opaque caller-supplied source identity.
        source_id: Option<SourceId>,
    },
    /// A parser over an iterator of characters.
    Iter {
        /// Parser currently producing events for this stack entry.
        parser: Parser<'static, BufferedInput<I>>,
        /// Human-readable source name returned by [`ParserStack::stack`].
        name: String,
        /// Opaque caller-supplied source identity.
        source_id: Option<SourceId>,
    },
    /// A parser over a custom input.
    Custom {
        /// Parser currently producing events for this stack entry.
        parser: Parser<'input, T>,
        /// Event consumed by the caller before pushing this parser.
        primed: Option<(Event<'input>, Span)>,
        /// First ID available to a primed child at push time. Zero disables the check.
        anchor_floor: usize,
        /// Human-readable source name returned by [`ParserStack::stack`].
        name: String,
        /// Opaque caller-supplied source identity.
        source_id: Option<SourceId>,
    },
    /// A parser over a replayed event stream.
    Replay {
        /// Replay parser currently producing pre-collected events for this stack entry.
        parser: ReplayParser<'input>,
        /// Human-readable source name returned by [`ParserStack::stack`].
        name: String,
        /// Opaque caller-supplied source identity.
        source_id: Option<SourceId>,
    },
}

impl<'input, I, T> AnyParser<'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    fn has_source_error(&self) -> bool {
        match self {
            Self::String { parser, .. } => parser.has_source_error(),
            Self::Iter { parser, .. } => parser.has_source_error(),
            Self::Custom { parser, .. } => parser.has_source_error(),
            Self::Replay { .. } => false,
        }
    }

    #[cfg(feature = "comments")]
    fn at_document_end(&self) -> bool {
        match self {
            Self::String { parser, .. } => parser.at_document_end(),
            Self::Iter { parser, .. } => parser.at_document_end(),
            Self::Custom { parser, .. } => parser.at_document_end(),
            Self::Replay { parser, .. } => parser.at_document_end,
        }
    }

    fn proceed_next_document(&mut self) -> Result<bool, ScanError> {
        match self {
            Self::String { parser, .. } => parser.proceed_next_document(),
            Self::Iter { parser, .. } => parser.proceed_next_document(),
            Self::Custom { parser, primed, .. } => {
                match primed {
                    Some((Event::StreamEnd, _)) => return Ok(false),
                    #[cfg(feature = "comments")]
                    Some((Event::Comment { .. }, _)) if parser.at_document_end() => {}
                    _ => *primed = None,
                }
                parser
                    .proceed_next_document()
                    .inspect_err(|_| *primed = None)
            }
            Self::Replay { parser, .. } => Ok(parser.proceed_next_document()),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::String { name, .. }
            | Self::Iter { name, .. }
            | Self::Custom { name, .. }
            | Self::Replay { name, .. } => name,
        }
    }

    fn next_event(&mut self) -> Option<ParseResult<'input>> {
        match self {
            Self::String { parser, .. } => parser.next_event(),
            Self::Iter { parser, .. } => parser.next_event(),
            Self::Custom {
                parser,
                primed,
                anchor_floor,
                ..
            } => {
                let result = primed.take().map(Ok).or_else(|| parser.next_event());
                if *anchor_floor == 0 {
                    return result;
                }
                let Some(Ok((event, span))) = &result else {
                    return result;
                };
                match event.anchor_id().or_else(|| event.alias_id()) {
                    Some(anchor_id) if anchor_id < *anchor_floor => {
                        let kind = ErrorKind::AnchorIdCollision {
                            anchor_id,
                            first_free_id: *anchor_floor,
                        };
                        Some(Err(ScanError::from_kind(span.start, kind)))
                    }
                    _ => result,
                }
            }
            Self::Replay { parser, .. } => parser.next_event(),
        }
    }

    fn source_id(&self) -> Option<SourceId> {
        match self {
            Self::String { source_id, .. }
            | Self::Iter { source_id, .. }
            | Self::Custom { source_id, .. }
            | Self::Replay { source_id, .. } => *source_id,
        }
    }

    fn set_source_id(&mut self, id: SourceId) {
        match self {
            Self::String { source_id, .. }
            | Self::Iter { source_id, .. }
            | Self::Custom { source_id, .. }
            | Self::Replay { source_id, .. } => *source_id = Some(id),
        }
    }

    fn anchor_offset(&self) -> usize {
        match self {
            AnyParser::String { parser, .. } => parser.anchor_offset(),
            AnyParser::Iter { parser, .. } => parser.anchor_offset(),
            AnyParser::Custom { parser, .. } => parser.anchor_offset(),
            AnyParser::Replay { parser, .. } => parser.anchor_offset(),
        }
    }

    fn set_anchor_offset(&mut self, offset: usize) {
        match self {
            AnyParser::String { parser, .. } => parser.set_anchor_offset(offset),
            AnyParser::Iter { parser, .. } => parser.set_anchor_offset(offset),
            AnyParser::Custom { parser, .. } => parser.set_anchor_offset(offset),
            AnyParser::Replay { parser, .. } => parser.set_anchor_offset(offset),
        }
    }
}

/// Borrowed names of active parser sources, from bottom to top.
///
/// Created by [`ParserStack::source_names`] without allocating.
pub struct SourceNames<'stack, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    parsers: core::slice::Iter<'stack, AnyParser<'input, I, T>>,
}

impl<'stack, 'input, I, T> Iterator for SourceNames<'stack, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    type Item = &'stack str;

    fn next(&mut self) -> Option<Self::Item> {
        self.parsers.next().map(AnyParser::name)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.parsers.size_hint()
    }
}

impl<'input, I, T> DoubleEndedIterator for SourceNames<'_, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    fn next_back(&mut self) -> Option<Self::Item> {
        self.parsers.next_back().map(AnyParser::name)
    }
}

impl<'input, I, T> ExactSizeIterator for SourceNames<'_, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
}

impl<'input, I, T> core::iter::FusedIterator for SourceNames<'_, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
}

/// Caller-supplied keys of active parser sources, from bottom to top.
///
/// Created by [`ParserStack::source_ids`] without allocating.
pub struct SourceIds<'stack, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    parsers: core::slice::Iter<'stack, AnyParser<'input, I, T>>,
}

impl<'input, I, T> Iterator for SourceIds<'_, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    type Item = Option<SourceId>;

    fn next(&mut self) -> Option<Self::Item> {
        self.parsers.next().map(AnyParser::source_id)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.parsers.size_hint()
    }
}

impl<'input, I, T> DoubleEndedIterator for SourceIds<'_, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    fn next_back(&mut self) -> Option<Self::Item> {
        self.parsers.next_back().map(AnyParser::source_id)
    }
}

impl<'input, I, T> ExactSizeIterator for SourceIds<'_, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
}

impl<'input, I, T> core::iter::FusedIterator for SourceIds<'_, 'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
}

/// A terminal input failure blocks recovery even after its source has been popped.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DocumentRecovery {
    Disabled,
    Enabled,
    Terminal,
}

/// A parser implementation that uses a stack for include-style parsing.
///
/// Note: `ParserStack` deliberately suppresses nested [`Event::StreamStart`] /
/// [`Event::DocumentStart`] events when more than one parser is stacked, and the tests assert
/// outputs where a nested parser starts directly with [`Event::MappingStart`] before the parent
/// stream/document wrapper appears.
///
/// That is exactly what we want for `!include`-style subtree injection.
///
/// Included parser events are replayed through the same event stream as parent events. With the
/// `comments` Cargo feature, this includes comment events unless emission is disabled through
/// [`ParserStack::with_options`]. Without the feature, comment events and their continuation state
/// are absent.
///
/// Anchor metadata is passed through from parsers that enable it. Each [`Parser`] emits
/// [`Event::Anchor`] immediately after its anchored node. Pushing another parser between
/// consuming that node and consuming its metadata can insert events between them in the
/// combined stream. If relying on adjacency, consume any pending anchor metadata before
/// calling [`Self::push_include`] or another push method.
///
/// Included [`Span`] values remain local to the included source. Use source-aware push methods
/// such as [`Self::push_str_parser_with_source_id`] and consume [`Self::next_sourced`] to associate
/// each result with an opaque caller-supplied key. This does not change events or spans, and the
/// existing iterator continues to return ordinary parse results. Errors also retain the nested
/// source names through [`ScanError::source_stack`].
pub struct ParserStack<'input, I = core::iter::Empty<char>, T = StrInput<'input>>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    options: Options,
    recovery: DocumentRecovery,
    parsers: Vec<AnyParser<'input, I, T>>,
    /// Stack depths and end spans of nested documents whose trailing comments are being read.
    #[cfg(feature = "comments")]
    pending_document_ends: Vec<(usize, Span)>,
    peeked: Option<ParseResult<'input>>,
    /// A child may be pushed after peeking, so record comment provenance at peek time.
    #[cfg(feature = "comments")]
    peeked_root_comment: bool,
    /// Source of the buffered or most recently emitted result, including popped sources.
    emitted_source_id: Option<SourceId>,
    stream_end_emitted: bool,
    #[allow(clippy::type_complexity)]
    include_resolver: Option<Box<dyn FnMut(&str) -> Result<Cow<'input, str>, ScanError> + 'input>>,
}

impl<'input, I, T> ParserStack<'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    /// Creates a new, empty parser stack.
    #[must_use]
    pub fn new() -> Self {
        Self::with_options(Options::default())
    }

    /// Creates a new, empty parser stack with the supplied parsing options.
    ///
    /// Options are applied to sources parsed internally by [`Self::push_include`]. Caller-supplied
    /// parsers retain their own parsing options, including [`Options::emit_unresolved_aliases`]
    /// and [`Options::emit_anchor_events`]. Unresolved alias and anchor metadata events from
    /// caller-supplied parsers and replay streams are passed through.
    /// With the `comments` Cargo feature, disabling comment emission also suppresses comment
    /// events from parsers and replay streams supplied by the caller. Construct caller-supplied
    /// parsers with emission disabled as well to avoid capturing comments before filtering them.
    /// Without the feature, comment events are absent and [`Options::emit_comments`] has no effect.
    #[must_use]
    pub fn with_options(options: Options) -> Self {
        Self {
            options,
            recovery: DocumentRecovery::Disabled,
            parsers: Vec::new(),
            #[cfg(feature = "comments")]
            pending_document_ends: Vec::new(),
            peeked: None,
            #[cfg(feature = "comments")]
            peeked_root_comment: false,
            emitted_source_id: None,
            stream_end_emitted: false,
            include_resolver: None,
        }
    }

    /// Enable [`Self::proceed_next_document`] for skipping documents and recovering
    /// from syntax errors in the root or an included source.
    ///
    /// Iteration still yields the original error and stops until recovery is requested.
    /// An input adapter failure remains terminal and releases its failing parser immediately.
    #[must_use]
    pub fn with_document_recovery(mut self) -> Self {
        if self.recovery == DocumentRecovery::Disabled {
            self.recovery = DocumentRecovery::Enabled;
        }
        self
    }

    /// Abandon the current root document and its included sources.
    ///
    /// Enable this with [`Self::with_document_recovery`] before parsing. Call it after
    /// a parse error, after [`Self::push_include`] fails, or to skip a healthy document.
    /// As with [`Parser::proceed_next_document`], calling it before parsing skips the
    /// first document. Immediately after [`Event::DocumentEnd`] it leaves the next
    /// document ready to read. Callers must discard their own partial nodes.
    ///
    /// Returns `true` if another root document remains, even if empty or malformed.
    /// At EOF it returns `false` and leaves any trailing comments and unread
    /// [`Event::StreamEnd`] available. It also returns `false` without advancing if
    /// recovery is disabled, no root is active, or an input failure ended parsing.
    /// Subsequent events retain the root source ID, original spans and anchor numbering.
    ///
    /// # Errors
    /// An input failure while seeking the boundary is terminal. If comment lookahead
    /// exceeds the buffer limit, iteration stops but this method can be retried.
    pub fn proceed_next_document(&mut self) -> Result<bool, ScanError> {
        if self.recovery != DocumentRecovery::Enabled {
            return Ok(false);
        }
        while self.parsers.len() > 1 {
            self.pop_parser_and_propagate_anchor_offset();
        }
        let Some(root) = self.parsers.last_mut() else {
            return Ok(false);
        };
        #[cfg(feature = "comments")]
        let keep_comment = self.peeked_root_comment && root.at_document_end();
        #[cfg(not(feature = "comments"))]
        let keep_comment = false;

        let result = root.proceed_next_document();
        if !keep_comment || result.is_err() {
            self.peeked = None;
        }
        self.stream_end_emitted = result.is_err();
        result.map_err(|error| self.abandon_failed_source(error))
    }

    /// Set the resolver used by [`Self::push_include`].
    ///
    /// The resolver receives the include name and returns the included YAML source text.
    pub fn set_resolver(
        &mut self,
        mut resolver: impl FnMut(&str) -> Result<String, ScanError> + 'input,
    ) {
        self.include_resolver = Some(Box::new(move |name| resolver(name).map(Cow::Owned)));
    }

    /// Set an include resolver whose source text can be borrowed for the stack's input lifetime.
    ///
    /// Unlike [`Self::set_resolver`], this path lets scalar, anchor, and tag token text in included
    /// documents borrow directly from the returned source, as well as comment text when the
    /// `comments` Cargo feature is enabled. The included document is still validated eagerly so
    /// resolution errors retain the same timing and source-stack context.
    pub fn set_borrowed_resolver(
        &mut self,
        mut resolver: impl FnMut(&str) -> Result<&'input str, ScanError> + 'input,
    ) {
        self.include_resolver = Some(Box::new(move |name| resolver(name).map(Cow::Borrowed)));
    }

    /// Resolve an include by name and push the resulting parser onto the stack.
    ///
    /// With the `comments` Cargo feature, comment events from the included content follow the
    /// setting passed to [`Self::with_options`]. Anchor metadata events likewise follow
    /// [`Options::emit_anchor_events`]. All event spans are local to the included content returned
    /// by the resolver.
    ///
    /// # Errors
    /// Returns `ScanError` if no resolver is configured, include resolution fails, or the
    /// included content cannot be parsed.
    pub fn push_include(&mut self, include_str: &str) -> Result<(), ScanError> {
        let resolved = match &mut self.include_resolver {
            Some(resolver) => resolver(include_str),
            None => {
                return Err(self.contextualize_include_error(
                    ScanError::from_kind(
                        crate::scanner::Marker::new(0, 1, 0),
                        ErrorKind::MissingIncludeResolver,
                    ),
                    include_str,
                ));
            }
        };
        let content = match resolved {
            Ok(content) => content,
            Err(error) => return Err(self.contextualize_include_error(error, include_str)),
        };
        let inherited_anchor_offset = self.parsers.last().map(AnyParser::anchor_offset);

        let (events, next_anchor_offset) = match content {
            Cow::Borrowed(content) => {
                let mut parser = Parser::new_from_str_with_options(content, self.options.clone());
                if let Some(anchor_offset) = inherited_anchor_offset {
                    parser.set_anchor_offset(anchor_offset);
                }
                let mut events = Vec::new();
                while let Some(event) = parser.next_event() {
                    match event {
                        Ok(event) => events.push(event),
                        Err(error) => {
                            return Err(self.contextualize_include_error(error, include_str));
                        }
                    }
                }
                (events, parser.anchor_offset())
            }
            Cow::Owned(content) => {
                let mut parser =
                    Parser::new_from_iter_with_options(content.chars(), self.options.clone());
                if let Some(anchor_offset) = inherited_anchor_offset {
                    parser.set_anchor_offset(anchor_offset);
                }
                let mut events = Vec::new();
                while let Some(event) = parser.next_event() {
                    match event {
                        Ok(event) => events.push(event),
                        Err(error) => {
                            return Err(self.contextualize_include_error(error, include_str));
                        }
                    }
                }
                (events, parser.anchor_offset())
            }
        };

        self.push_replay_parser(
            ReplayParser::new(events, next_anchor_offset),
            include_str.into(),
        );
        Ok(())
    }

    /// Resolve and push an include with a caller-supplied source key.
    ///
    /// Eager resolution or parsing failures carry the supplied key. Successfully pushed content
    /// carries it on every result returned by [`Self::next_sourced`].
    ///
    /// # Errors
    /// Returns a sourced error under the same conditions as [`Self::push_include`].
    pub fn push_include_with_source_id(
        &mut self,
        include_str: &str,
        source_id: SourceId,
    ) -> Result<(), Sourced<ScanError>> {
        self.push_include(include_str).map_err(|value| Sourced {
            source_id: Some(source_id),
            value,
        })?;
        self.set_pushed_source_id(source_id);
        Ok(())
    }

    fn set_pushed_source_id(&mut self, source_id: SourceId) {
        // Every caller has just successfully pushed a parser.
        if let Some(parser) = self.parsers.last_mut() {
            parser.set_source_id(source_id);
        }
    }

    fn contextualize_include_error(&self, error: ScanError, include_str: &str) -> ScanError {
        let mut source_stack = self.stack();
        source_stack.push(include_str.into());
        error.with_source_stack(source_stack)
    }

    fn prepare_for_push(&mut self) {
        if matches!(self.peeked, Some(Ok((Event::StreamEnd, _)))) {
            self.peeked = None;
        }
    }

    /// Push a string parser onto the stack.
    ///
    /// The pushed parser inherits the current anchor offset so anchors remain unique across stacked
    /// sources. `name` is returned by [`Self::stack`] for diagnostics.
    pub fn push_str_parser(&mut self, mut parser: Parser<'input, StrInput<'input>>, name: String) {
        self.prepare_for_push();
        if let Some(parent) = self.parsers.last() {
            parser.set_anchor_offset(parent.anchor_offset());
        }
        self.parsers.push(AnyParser::String {
            parser,
            name,
            source_id: None,
        });
    }

    /// Push an iterator-backed parser onto the stack.
    ///
    /// The pushed parser inherits the current anchor offset so anchors remain unique across stacked
    /// sources. `name` is returned by [`Self::stack`] for diagnostics.
    pub fn push_iter_parser(
        &mut self,
        mut parser: Parser<'static, BufferedInput<I>>,
        name: String,
    ) {
        self.prepare_for_push();
        if let Some(parent) = self.parsers.last() {
            parser.set_anchor_offset(parent.anchor_offset());
        }
        self.parsers.push(AnyParser::Iter {
            parser,
            name,
            source_id: None,
        });
    }

    /// Push a custom-input parser onto the stack.
    ///
    /// The pushed parser inherits the current anchor offset so anchors remain unique across stacked
    /// sources. `name` is returned by [`Self::stack`] for diagnostics.
    pub fn push_custom_parser(&mut self, mut parser: Parser<'input, T>, name: String) {
        self.prepare_for_push();
        if let Some(parent) = self.parsers.last() {
            parser.set_anchor_offset(parent.anchor_offset());
        }
        self.parsers.push(AnyParser::Custom {
            parser,
            primed: None,
            anchor_floor: 0,
            name,
            source_id: None,
        });
    }

    /// Push a replay parser onto the stack.
    ///
    /// Replay parsers are used for included content that has already been parsed into events.
    /// `name` is returned by [`Self::stack`] for diagnostics.
    pub fn push_replay_parser(&mut self, mut parser: ReplayParser<'input>, name: String) {
        self.prepare_for_push();
        if let Some(parent) = self.parsers.last() {
            let inherited = parent.anchor_offset();
            parser.set_anchor_offset(parser.anchor_offset().max(inherited));
        }

        self.parsers.push(AnyParser::Replay {
            parser,
            name,
            source_id: None,
        });
    }

    /// Push a custom parser and set the first event that should be returned from it.
    ///
    /// This is used when the caller has already consumed the parser's first event before deciding
    /// to place it on the stack. The event follows the same filtering rules as subsequent events
    /// from this source. Before reading anchored nodes, call
    /// `parser.set_anchor_offset(parser.anchor_offset().max(stack.current_anchor_offset()))`.
    /// This preserves the parser's starting ID when the stack's offset is zero. For a replay
    /// parent, reserve its unread anchor IDs as described in [`ReplayParser::new`].
    /// If [`Event::anchor_id`] or [`Event::alias_id`] yields an ID below the stack's offset
    /// at push time, reading that event returns [`ErrorKind::AnchorIdCollision`]. This can
    /// happen if the child read an anchor before being seeded, or if the parent advanced
    /// after seeding.
    pub fn push_custom_parser_with_current(
        &mut self,
        mut parser: Parser<'input, T>,
        name: String,
        current: (Event<'input>, Span),
    ) {
        self.prepare_for_push();
        let anchor_floor = self.current_anchor_offset();
        parser.set_anchor_offset(parser.anchor_offset().max(anchor_floor));
        self.parsers.push(AnyParser::Custom {
            parser,
            primed: Some(current),
            anchor_floor,
            name,
            source_id: None,
        });
    }

    /// Push a string parser with a source key returned by [`Self::next_sourced`].
    pub fn push_str_parser_with_source_id(
        &mut self,
        parser: Parser<'input, StrInput<'input>>,
        name: String,
        source_id: SourceId,
    ) {
        self.push_str_parser(parser, name);
        self.set_pushed_source_id(source_id);
    }

    /// Push an iterator parser with a source key returned by [`Self::next_sourced`].
    pub fn push_iter_parser_with_source_id(
        &mut self,
        parser: Parser<'static, BufferedInput<I>>,
        name: String,
        source_id: SourceId,
    ) {
        self.push_iter_parser(parser, name);
        self.set_pushed_source_id(source_id);
    }

    /// Push a custom parser with a source key returned by [`Self::next_sourced`].
    pub fn push_custom_parser_with_source_id(
        &mut self,
        parser: Parser<'input, T>,
        name: String,
        source_id: SourceId,
    ) {
        self.push_custom_parser(parser, name);
        self.set_pushed_source_id(source_id);
    }

    /// Push replayed events with a source key returned by [`Self::next_sourced`].
    pub fn push_replay_parser_with_source_id(
        &mut self,
        parser: ReplayParser<'input>,
        name: String,
        source_id: SourceId,
    ) {
        self.push_replay_parser(parser, name);
        self.set_pushed_source_id(source_id);
    }

    /// Push a custom parser and its already consumed first event with a source key.
    ///
    /// Both the supplied event and subsequent parser results retain `source_id`.
    /// See [`Self::push_custom_parser_with_current`] for anchor preparation and event filtering.
    pub fn push_custom_parser_with_current_and_source_id(
        &mut self,
        parser: Parser<'input, T>,
        name: String,
        current: (Event<'input>, Span),
        source_id: SourceId,
    ) {
        self.push_custom_parser_with_current(parser, name, current);
        self.set_pushed_source_id(source_id);
    }

    /// Return the anchor offset that a newly pushed parser should inherit.
    #[must_use]
    pub fn current_anchor_offset(&self) -> usize {
        self.parsers.last().map_or(0, AnyParser::anchor_offset)
    }

    /// Return the number of active parsers without allocating.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.parsers.len()
    }

    /// Borrow active source names from bottom to top without allocating.
    #[must_use]
    pub fn source_names(&self) -> SourceNames<'_, 'input, I, T> {
        SourceNames {
            parsers: self.parsers.iter(),
        }
    }

    /// Return active source keys from bottom to top without allocating.
    #[must_use]
    pub fn source_ids(&self) -> SourceIds<'_, 'input, I, T> {
        SourceIds {
            parsers: self.parsers.iter(),
        }
    }

    /// Return the key of the currently active top parser, if one was supplied.
    ///
    /// This describes the active stack, not the source of a previously emitted event or error.
    /// Use [`Self::next_sourced`] for that association, which survives source removal.
    #[must_use]
    pub fn current_source_id(&self) -> Option<SourceId> {
        self.parsers.last().and_then(AnyParser::source_id)
    }

    /// Return owned names of active sources, from bottom to top.
    ///
    /// Use [`Self::source_names`] to inspect names without cloning, or [`Self::depth`] when only
    /// the number of active parsers is needed.
    #[must_use]
    pub fn stack(&self) -> Vec<String> {
        self.source_names().map(String::from).collect()
    }

    /// Consume the next parse result together with its caller-supplied source key.
    ///
    /// This shares iteration and lookahead state with [`ParserTrait::peek`] and
    /// [`Iterator::next`]. A result buffered by `peek` retains its original key even if another
    /// parser is subsequently pushed. Pushing after a peeked stream end replaces that end with
    /// the new source. An error retains the failing key after that source is popped. Sources
    /// pushed through the ordinary methods have no key.
    pub fn next_sourced(&mut self) -> Option<Sourced<ParseResult<'input>>> {
        let value = self.next_event()?;
        Some(Sourced {
            source_id: self.emitted_source_id,
            value,
        })
    }

    fn contextualize_error(&self, error: ScanError) -> ScanError {
        if self.parsers.len() > 1 {
            error.with_source_stack(self.stack())
        } else {
            error
        }
    }

    fn abandon_failed_source(&mut self, error: ScanError) -> ScanError {
        let error = self.contextualize_error(error);
        if self.recovery == DocumentRecovery::Enabled {
            if self.parsers.last().is_some_and(AnyParser::has_source_error) {
                self.recovery = DocumentRecovery::Terminal;
            } else if self.parsers.len() == 1 {
                return error;
            }
        }
        self.pop_parser_and_propagate_anchor_offset();
        error
    }

    fn propagate_anchor_offset_from_popped(&mut self, popped: &AnyParser<'input, I, T>) {
        if let Some(parent) = self.parsers.last_mut() {
            let next_offset = parent.anchor_offset().max(popped.anchor_offset());
            parent.set_anchor_offset(next_offset);
        }
    }

    /// Pop the current parser and propagate its anchor offset to its parent.
    ///
    /// # Panics
    /// Panics if the parser stack is empty.
    #[track_caller]
    fn pop_parser_and_propagate_anchor_offset(&mut self) {
        #[cfg(feature = "comments")]
        if self
            .pending_document_ends
            .last()
            .is_some_and(|(depth, _)| *depth == self.parsers.len())
        {
            self.pending_document_ends.pop();
        }
        let popped = self.parsers.pop().unwrap();
        self.propagate_anchor_offset_from_popped(&popped);
    }

    // Keep source transitions and their comment-aware completion checks together.
    #[allow(clippy::too_many_lines)]
    fn next_event_impl(&mut self) -> Result<(Event<'input>, Span), ScanError> {
        loop {
            let Some(any_parser) = self.parsers.last_mut() else {
                self.emitted_source_id = None;
                return Ok((
                    Event::StreamEnd,
                    Span::empty(crate::scanner::Marker::new(0, 1, 0)),
                ));
            };

            self.emitted_source_id = any_parser.source_id();
            let res = any_parser.next_event();

            #[cfg(feature = "comments")]
            if let Some(&(depth, span)) = self.pending_document_ends.last() {
                if depth == self.parsers.len()
                    && matches!(&res, Some(Ok((event, _)))
                        if !matches!(event, Event::Comment { .. } | Event::StreamEnd))
                {
                    return Err(self.abandon_failed_source(ScanError::from_kind(
                        span.start,
                        ErrorKind::MultipleDocumentsUnsupported,
                    )));
                }
            }

            match res {
                Some(Ok((event @ Event::StreamEnd, span))) => {
                    if self.parsers.len() == 1 {
                        self.parsers.pop();
                        return Ok((event, span));
                    }
                    self.pop_parser_and_propagate_anchor_offset();
                }
                None => {
                    if self.parsers.len() == 1 {
                        self.parsers.pop();
                        return Ok((
                            Event::StreamEnd,
                            Span::empty(crate::scanner::Marker::new(0, 1, 0)),
                        ));
                    }
                    self.pop_parser_and_propagate_anchor_offset();
                }
                Some(Err(e)) => {
                    return self.abandon_failed_source(e).into_result();
                }
                Some(Ok((event @ Event::DocumentEnd { .. }, span))) => {
                    if self.parsers.len() == 1 {
                        return Ok((event, span));
                    }

                    #[cfg(feature = "comments")]
                    {
                        // Retain the end span while emitting trailing comments across calls and
                        // pushes of other parsers.
                        self.pending_document_ends.push((self.parsers.len(), span));
                    }
                    #[cfg(not(feature = "comments"))]
                    {
                        // Without comment events, completion can be checked immediately without
                        // retaining a pending end span or allocating continuation state.
                        let next = self.parsers.last_mut().unwrap().next_event();
                        match next {
                            Some(Ok((Event::StreamEnd, _))) | None => {
                                self.pop_parser_and_propagate_anchor_offset();
                            }
                            Some(Err(error)) => {
                                return Err(self.abandon_failed_source(error));
                            }
                            Some(Ok(_)) => {
                                return Err(self.abandon_failed_source(ScanError::from_kind(
                                    span.start,
                                    ErrorKind::MultipleDocumentsUnsupported,
                                )));
                            }
                        }
                    }
                }
                Some(Ok(event)) => {
                    #[cfg(feature = "comments")]
                    if !self.options.emit_comments && matches!(event.0, Event::Comment { .. }) {
                        continue;
                    }
                    if self.parsers.len() > 1
                        && matches!(event.0, Event::StreamStart | Event::DocumentStart { .. })
                    {
                        continue;
                    }
                    return Ok(event);
                }
            }
        }
    }
}

impl<'input, I, T> Default for ParserStack<'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<'input, I, T> ParserTrait<'input> for ParserStack<'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    fn peek(&mut self) -> Option<Result<&(Event<'input>, Span), ScanError>> {
        if self.stream_end_emitted {
            return None;
        }
        if self.peeked.is_none() {
            self.peeked = Some(self.next_event_impl());
            #[cfg(feature = "comments")]
            {
                self.peeked_root_comment = self.parsers.len() == 1
                    && matches!(self.peeked, Some(Ok((Event::Comment { .. }, _))));
            }
        }
        Some(self.peeked.as_ref()?.as_ref().map_err(Clone::clone))
    }

    fn next_event(&mut self) -> Option<ParseResult<'input>> {
        if self.stream_end_emitted {
            return None;
        }
        let result = self.peeked.take().unwrap_or_else(|| self.next_event_impl());
        self.stream_end_emitted = matches!(result, Err(_) | Ok((Event::StreamEnd, _)));
        Some(result)
    }

    fn load<R: SpannedEventReceiver<'input>>(
        &mut self,
        recv: &mut R,
        multi: bool,
    ) -> Result<(), ScanError> {
        while let Some(res) = self.next_event() {
            // Fetch the next event from the active stack entry.
            let (ev, span) = res?;

            // Track whether to stop based on `multi`.
            let is_doc_end = matches!(ev, Event::DocumentEnd { .. });
            let is_stream_end = matches!(ev, Event::StreamEnd);

            recv.on_event(ev, span);

            if is_stream_end {
                break;
            }

            // Stop after one document when multi-document parsing is disabled.
            if !multi && is_doc_end {
                break;
            }
        }

        Ok(())
    }
}

impl<'input, I, T> Iterator for ParserStack<'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
    type Item = Result<(Event<'input>, Span), ScanError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_event()
    }
}

impl<'input, I, T> core::iter::FusedIterator for ParserStack<'input, I, T>
where
    I: Iterator<Item = char>,
    T: BorrowedInput<'input>,
{
}
