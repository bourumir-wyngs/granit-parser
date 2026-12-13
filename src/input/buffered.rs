use crate::char_traits::is_breakz;
use crate::error::ErrorKind;
use crate::input::{BorrowedInput, Input};

use alloc::string::String;

/// The size of the [`BufferedInput`] buffer.
///
/// The buffer is statically allocated to avoid conditions for reallocations each time we
/// consume/push a character. As of now, almost all lookaheads are 4 characters maximum, except:
///   - Escape sequences parsing: some escape codes are 8 characters
///   - Scanning indent in scalars: this looks ahead `indent + 2` characters
///
/// This constant must be set to at least 8. When scanning indent in scalars, the lookahead is done
/// in a single call if and only if the indent is `BUFFER_LEN - 2` or less. If the indent is higher
/// than that, the code will fall back to a loop of lookaheads.
const BUFFER_LEN: usize = 16;

/// A wrapper around an [`Iterator`] of [`char`]s with a buffer.
///
/// The YAML scanner often needs some lookahead. With fully allocated buffers such as `String` or
/// `&str`, this is not an issue. However, with streams, we need to have a way of peeking multiple
/// characters at a time and sometimes pushing some back into the stream.
/// Doing this directly with iterator adapters would require pulling in all of `itertools` for one
/// method, so this structure keeps the buffering local.
#[allow(clippy::module_name_repetitions)]
pub struct BufferedInput<T: Iterator<Item = char>> {
    /// The iterator source.
    input: T,
    /// Ring of real characters. Lookahead past the end reads as NUL without storing padding.
    buffer: [char; BUFFER_LEN],
    /// Index of the next character to consume.
    front: usize,
    /// Number of real characters, including any literal NULs.
    buffered: usize,
    /// Largest active lookahead window requested by the scanner.
    lookahead: usize,
    /// Whether the wrapped iterator has reported EOF.
    source_exhausted: bool,
}

impl<T: Iterator<Item = char>> BufferedInput<T> {
    /// Create a new [`BufferedInput`] over the given character iterator.
    #[must_use]
    pub fn new(input: T) -> Self {
        Self {
            input,
            buffer: ['\0'; BUFFER_LEN],
            front: 0,
            buffered: 0,
            lookahead: 0,
            source_exhausted: false,
        }
    }

    fn get(&self, offset: usize) -> Option<char> {
        (offset < self.buffered).then(|| self.buffer[(self.front + offset) % BUFFER_LEN])
    }

    fn push(&mut self, character: char) {
        self.buffer[(self.front + self.buffered) % BUFFER_LEN] = character;
        self.buffered += 1;
    }

    fn pop(&mut self) -> Option<char> {
        let character = self.get(0)?;
        self.front = (self.front + 1) % BUFFER_LEN;
        self.buffered -= 1;
        Some(character)
    }

    fn read_source(&mut self) -> Option<char> {
        if self.source_exhausted {
            return None;
        }
        let character = self.input.next();
        self.source_exhausted = character.is_none();
        character
    }

    fn fill_lookahead(&mut self) {
        while self.buffered < self.lookahead {
            let Some(c) = self.read_source() else {
                break;
            };
            self.push(c);
        }
    }

    fn raw_read_front(&mut self) -> Option<char> {
        // In a full window, the just-consumed slot is also the slot to refill.
        if self.buffered == BUFFER_LEN {
            // A refill that discovers EOF leaves at least one slot empty.
            debug_assert!(!self.source_exhausted);
            if let Some(next) = self.input.next() {
                let value = core::mem::replace(&mut self.buffer[self.front % BUFFER_LEN], next);
                self.front = (self.front + 1) % BUFFER_LEN;
                return Some(value);
            }
            self.source_exhausted = true;
        }
        self.read_front_and_refill()
    }

    // Keep refill and EOF handling off the hot path for a full lookahead window.
    #[inline(never)]
    fn read_front_and_refill(&mut self) -> Option<char> {
        let character = self.pop().or_else(|| self.read_source())?;
        self.fill_lookahead();
        Some(character)
    }
}

impl<T: Iterator<Item = char>> Input for BufferedInput<T> {
    #[inline]
    fn lookahead(&mut self, count: usize) {
        // Consuming methods restore the active window before returning.
        debug_assert!(self.buffered >= self.lookahead || self.source_exhausted);
        if count > self.lookahead {
            self.lookahead = count.min(BUFFER_LEN);
            self.fill_lookahead();
        }
    }

    #[inline]
    fn buflen(&self) -> usize {
        self.lookahead
    }

    #[inline]
    fn bufmaxlen(&self) -> usize {
        BUFFER_LEN
    }

    #[inline]
    fn raw_read_ch(&mut self) -> char {
        self.raw_read_front().unwrap_or('\0')
    }

    #[inline]
    fn raw_read_non_breakz_ch(&mut self) -> Option<char> {
        if let Some(c) = self.get(0) {
            if is_breakz(c) {
                None
            } else {
                self.raw_read_front()
            }
        } else {
            let c = self.read_source()?;
            if is_breakz(c) {
                self.push(c);
                None
            } else {
                self.fill_lookahead();
                Some(c)
            }
        }
    }

    fn fetch_block_scalar_line(&mut self, out: &mut String) -> usize {
        let mut consumed = 0;

        // Drain existing lookahead before reading directly from the iterator.
        // Leave a real delimiter at the front of the logical stream.
        while let Some(character) = self.get(0) {
            if is_breakz(character) {
                self.fill_lookahead();
                return consumed;
            }
            self.pop();
            out.push(character);
            consumed += 1;
        }

        if !self.source_exhausted {
            for character in self.input.by_ref() {
                if is_breakz(character) {
                    self.push(character);
                    self.fill_lookahead();
                    return consumed;
                }
                out.push(character);
                consumed += 1;
            }
            self.source_exhausted = true;
        }

        // Restore the active window once for the entire line, including at EOF. A
        // fallible iterator's first error stays latched in its adapter during this refill.
        self.fill_lookahead();
        consumed
    }

    #[inline]
    fn skip(&mut self) {
        self.raw_read_front();
    }

    #[inline]
    fn skip_n(&mut self, count: usize) {
        for _ in 0..count {
            if self.raw_read_front().is_none() {
                break;
            }
        }
    }

    #[inline]
    fn peek(&self) -> char {
        self.get(0).unwrap_or('\0')
    }

    #[inline]
    fn peek_nth(&self, n: usize) -> char {
        self.get(n).unwrap_or('\0')
    }

    #[inline]
    fn next_is_z(&self) -> bool {
        self.source_exhausted && self.buffered == 0
    }
}

/// `BufferedInput` does not support zero-copy slicing since it's a streaming input
/// without stable backing storage. It can therefore participate in parsers with any
/// source lifetime without promising borrowed data from its iterator.
impl<'input, T: Iterator<Item = char>> BorrowedInput<'input> for BufferedInput<T> {
    #[inline]
    fn slice_borrowed(&self, _start: usize, _end: usize) -> Option<&'input str> {
        None
    }
}

/// Adapter that exposes successful items to [`BufferedInput`] and latches the first source error.
struct FallibleChars<T: Iterator<Item = Result<char, ErrorKind>>> {
    input: T,
    error: Option<ErrorKind>,
    finished: bool,
}

impl<T: Iterator<Item = Result<char, ErrorKind>>> FallibleChars<T> {
    fn new(input: T) -> Self {
        Self {
            input,
            error: None,
            finished: false,
        }
    }
}

impl<T: Iterator<Item = Result<char, ErrorKind>>> Iterator for FallibleChars<T> {
    type Item = char;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }

        match self.input.next() {
            Some(Ok(c)) => Some(c),
            Some(Err(error)) => {
                self.error = Some(error);
                self.finished = true;
                None
            }
            None => {
                self.finished = true;
                None
            }
        }
    }
}

/// A buffered wrapper around a fallible iterator of characters.
///
/// The iterator uses its normal `None` return value for clean end-of-input and returns source
/// failures as `Some(Err(error))`, where `error` is an [`ErrorKind`]. The first error is latched,
/// parsing becomes terminal, and the underlying iterator is never polled again.
#[allow(clippy::module_name_repetitions)]
pub struct FallibleBufferedInput<T: Iterator<Item = Result<char, ErrorKind>>> {
    inner: BufferedInput<FallibleChars<T>>,
}

impl<T: Iterator<Item = Result<char, ErrorKind>>> FallibleBufferedInput<T> {
    /// Create a buffered input over a fallible character iterator.
    #[must_use]
    pub fn new(input: T) -> Self {
        Self {
            inner: BufferedInput::new(FallibleChars::new(input)),
        }
    }
}

impl<T: Iterator<Item = Result<char, ErrorKind>>> Input for FallibleBufferedInput<T> {
    #[inline]
    fn lookahead(&mut self, count: usize) {
        self.inner.lookahead(count);
    }

    #[inline]
    fn buflen(&self) -> usize {
        self.inner.buflen()
    }

    #[inline]
    fn bufmaxlen(&self) -> usize {
        self.inner.bufmaxlen()
    }

    #[inline]
    fn raw_read_ch(&mut self) -> char {
        self.inner.raw_read_ch()
    }

    #[inline]
    fn raw_read_non_breakz_ch(&mut self) -> Option<char> {
        self.inner.raw_read_non_breakz_ch()
    }

    #[inline]
    fn fetch_block_scalar_line(&mut self, out: &mut String) -> usize {
        self.inner.fetch_block_scalar_line(out)
    }

    #[inline]
    fn skip(&mut self) {
        self.inner.skip();
    }

    #[inline]
    fn skip_n(&mut self, count: usize) {
        self.inner.skip_n(count);
    }

    #[inline]
    fn peek(&self) -> char {
        self.inner.peek()
    }

    #[inline]
    fn peek_nth(&self, n: usize) -> char {
        self.inner.peek_nth(n)
    }

    #[inline]
    fn next_is_z(&self) -> bool {
        self.inner.next_is_z()
    }

    #[inline]
    fn take_source_error(&mut self) -> Option<ErrorKind> {
        self.inner.input.error.take()
    }
}

/// `FallibleBufferedInput` is a streaming input and cannot provide stable borrowed slices.
/// Its iterator may borrow data independently of the parser's source lifetime.
impl<'input, T: Iterator<Item = Result<char, ErrorKind>>> BorrowedInput<'input>
    for FallibleBufferedInput<T>
{
    #[inline]
    fn slice_borrowed(&self, _start: usize, _end: usize) -> Option<&'input str> {
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::input::str::StrInput;

    use super::*;

    #[test]
    fn lookahead_larger_than_buffer_is_clamped() {
        let mut input = BufferedInput::new("abc".chars());

        input.lookahead(BUFFER_LEN + 8);

        assert_eq!(input.buflen(), BUFFER_LEN);
        assert_eq!(input.peek(), 'a');
        assert_eq!(input.peek_nth(1), 'b');
        assert_eq!(input.peek_nth(2), 'c');
        assert_eq!(input.peek_nth(3), '\0');
    }

    #[test]
    fn raw_reads_use_stream_front_and_report_eof() {
        let mut input = BufferedInput::new("a".chars());

        assert_eq!(input.raw_read_ch(), 'a');
        assert_eq!(input.raw_read_ch(), '\0');

        let mut input = BufferedInput::new("ab".chars());
        input.lookahead(1);
        assert_eq!(input.raw_read_ch(), 'a');
        assert_eq!(input.peek(), 'b');
    }

    #[test]
    fn raw_read_non_breakz_leaves_break_at_stream_front() {
        let mut input = BufferedInput::new("a\n".chars());

        assert_eq!(input.raw_read_non_breakz_ch(), Some('a'));
        assert_eq!(input.raw_read_non_breakz_ch(), None);
        assert_eq!(input.peek(), '\n');
        input.lookahead(1);
        assert_eq!(input.buflen(), 1);
        assert_eq!(input.peek(), '\n');

        let mut empty = BufferedInput::new("".chars());
        assert_eq!(empty.raw_read_non_breakz_ch(), None);
    }

    #[test]
    fn skip_n_consumes_stream_front_and_preserves_lookahead_window() {
        let mut input = BufferedInput::new("abcdef".chars());

        input.lookahead(5);
        input.skip_n(2);

        assert_eq!(input.buflen(), 5);
        assert_eq!(input.peek(), 'c');
        assert_eq!(input.peek_nth(3), 'f');
        assert_eq!(input.peek_nth(4), '\0');
    }

    #[test]
    fn skip_without_lookahead_consumes_like_str_input() {
        let mut buffered = BufferedInput::new("ab".chars());
        buffered.skip();
        buffered.lookahead(1);

        let mut str_input = StrInput::new("ab");
        str_input.skip();
        str_input.lookahead(1);

        assert_eq!(buffered.peek(), str_input.peek());
    }

    #[test]
    fn skip_n_saturates_at_eof_like_str_input() {
        let mut buffered = BufferedInput::new("abc".chars());
        buffered.lookahead(1);
        buffered.skip_n(8);
        buffered.lookahead(1);

        let mut str_input = StrInput::new("abc");
        str_input.lookahead(1);
        str_input.skip_n(8);
        str_input.lookahead(1);

        assert_eq!(buffered.peek(), str_input.peek());
    }

    #[test]
    fn buflen_matches_str_input_lookahead_window_after_consumption() {
        let mut buffered = BufferedInput::new("ab".chars());
        buffered.lookahead(2);
        buffered.skip();
        buffered.skip();

        let mut str_input = StrInput::new("ab");
        str_input.lookahead(2);
        str_input.skip();
        str_input.skip();

        assert_eq!(buffered.buflen(), str_input.buflen());
        assert_eq!(buffered.buf_is_empty(), str_input.buf_is_empty());
        assert_eq!(buffered.peek(), str_input.peek());
    }

    #[test]
    fn full_window_wraps_and_distinguishes_literal_nul_from_eof() {
        let text = "0123456789abcdefghijklmnopqrstuv\0é";
        let mut source = text.chars();
        let mut exhausted = false;
        let mut input = BufferedInput::new(core::iter::from_fn(|| {
            assert!(!exhausted, "polled the source after EOF");
            let next = source.next();
            exhausted = next.is_none();
            next
        }));
        input.lookahead(BUFFER_LEN);
        let mut remaining = text.chars();
        for expected in text.chars() {
            assert!(!input.next_is_z());
            assert_eq!(input.peek(), expected);
            assert_eq!(
                input.peek_nth(BUFFER_LEN - 1),
                remaining.clone().nth(BUFFER_LEN - 1).unwrap_or('\0')
            );
            assert_eq!(input.raw_read_ch(), expected);
            remaining.next();
        }
        assert_eq!(input.buflen(), BUFFER_LEN);
        assert!(input.next_is_z());
        assert_eq!(input.raw_read_ch(), '\0');
        input.skip_n(BUFFER_LEN);
        assert!(input.next_is_z());
    }

    #[test]
    fn fallible_full_window_retains_buffered_characters_when_refill_fails() {
        let error = ErrorKind::InputIo {
            error: crate::InputIoError::from_message("refill failed"),
        };
        let source = core::iter::repeat(Ok('x'))
            .take(BUFFER_LEN)
            .chain(core::iter::once(Err(error.clone())))
            .chain(core::iter::once_with(|| {
                panic!("polled after source error")
            }));
        let mut input = FallibleBufferedInput::new(source);
        input.lookahead(BUFFER_LEN);
        assert!(input.take_source_error().is_none());
        assert_eq!(input.raw_read_ch(), 'x');
        assert_eq!(input.take_source_error(), Some(error));
        assert_eq!(input.peek_nth(BUFFER_LEN - 2), 'x');
        assert_eq!(input.peek_nth(BUFFER_LEN - 1), '\0');
        input.skip_n(BUFFER_LEN - 1);
        assert!(input.next_is_z());
        assert!(input.take_source_error().is_none());
    }

    #[test]
    fn streaming_input_never_borrows_slices() {
        let input = BufferedInput::new("abc".chars());

        assert_eq!(BorrowedInput::slice_borrowed(&input, 0, 1), None);
    }
}
