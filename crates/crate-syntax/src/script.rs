//! Highlighter for JavaScript and TypeScript, with the styles Kate gives their words.

use crate::code::block;
use crate::text::{is_start, is_word, listed, Cursor, PLAIN, SLANTED};
use crate::{Style, BOLD};
use Style::*;

/// What is still open at the end of a line.
#[derive(Clone, Debug, PartialEq)]
pub enum Open {
    Block(usize, bool),
    /// `{`, inside which `name:` is a key.
    Brace,
    Template,
    /// `${` in a template.
    Field,
    /// A string that goes on after a backslash.
    Text(u8),
}

#[derive(Default, Clone, Debug, PartialEq)]
pub struct State {
    pub open: Vec<Open>,
    /// Whether a `/` now divides instead of starting a regular expression.
    divides: bool,
}

const CONTROL: &str = "await break case catch continue debugger do else finally for if return switch throw try while with";
const KEYWORDS: &str = "const delete function get in instanceof new of set this typeof var void";
const RESERVED: &str = "arguments async class enum extends implements interface let private protected public static super yield";
const TS_RESERVED: &str = "abstract declare get readonly set type";
const MODULE: &str = "as default export from import package";
const VALUES: &str = "Infinity NaN false null true undefined";
const TS_TYPES: &str = "any bigint boolean never null number object string symbol undefined unknown void";
const CLASSES: &str = "Array ArrayBuffer Atomics BigInt BigInt64Array BigUint64Array Boolean DataView Date Error EvalError FinalizationRegistry Float32Array Float64Array Function Generator GeneratorFunction Int16Array Int32Array Int8Array InternalError Intl JSON Map Math Number Object Promise Proxy RangeError ReferenceError Reflect RegExp SIMD Set SharedArrayBuffer String Symbol SyntaxError TypeError TypedArray URIError Uint16Array Uint32Array Uint8Array Uint8ClampedArray WeakMap WeakRef WeakSet console process Blob CSS CustomEvent Document DocumentFragment DOMParser Element Event EventSource EventTarget File FileList FileReader FormData Headers HTMLCollection HTMLElement Image ImageData KeyboardEvent MessageChannel MessagePort MouseEvent MutationObserver Node NodeList Notification Performance Range Request Response Selection Storage TextDecoder TextEncoder Touch URL URLSearchParams WebSocket Window Worker XMLHttpRequest Buffer EventEmitter ReadStream Server Socket Stream WriteStream GLOBAL __dirname __filename global root document event navigator performance screen window";
const FUNCTIONS: &str = "clearInterval clearTimeout decodeURI decodeURIComponent encodeURI encodeURIComponent escape eval isFinite isNaN parseFloat parseInt require setInterval setTimeout super unescape uneval";
/// Objects whose members Kate knows by name.
const KNOWN: &str = "Math Number Promise JSON console process document event navigator performance screen window";
const MEMBERS: &str = "assert clear count debug dir error group groupCollapsed groupEnd info log profile profileEnd table time timeEnd timeStamp trace warn abs acos acosh asin asinh atan atan2 atanh cbrt ceil clz32 cos cosh exp expm1 floor fround hypot imul log10 log1p log2 max min pow random round sign sin sinh sqrt tan tanh trunc parse stringify all catch finally race reject resolve then abort chdir cwd disconnect exit hrtime kill memoryUsage nextTick send umask uptime addEventListener appendChild createElement createElementNS createTextNode dispatchEvent focus getElementById getElementsByClassName getElementsByName getElementsByTagName querySelector querySelectorAll removeChild removeEventListener write writeln close open preventDefault stopPropagation getSelection";
const PROPERTIES: &str = "arch argv config env execArgv execPath exitCode pid platform release stderr stdin stdout title version versions body cookie documentElement domain forms head images links location readyState referrer innerHeight innerWidth outerHeight outerWidth history parent self top target type key keyCode width height userAgent language";
const CONSTANTS: &str = "EPSILON MAX_SAFE_INTEGER MAX_VALUE MIN_SAFE_INTEGER MIN_VALUE NEGATIVE_INFINITY POSITIVE_INFINITY E LN10 LN2 LOG10E LOG2E PI SQRT1_2 SQRT2 ELEMENT_NODE TEXT_NODE COMMENT_NODE DOCUMENT_NODE ATTRIBUTE_NODE";

fn name_end(c: &Cursor<'_>, mut i: usize) -> usize {
    while is_word(c.at(i)) || c.at(i) == b'$' {
        i += 1;
    }
    i
}

pub fn line(typed: bool, state: &mut State, c: &mut Cursor<'_>) {
    // Whether a type is expected: after `:` or `as`.
    let mut typing = false;
    state.divides = false;
    while !c.done() {
        let b = c.peek(0);
        match state.open.last_mut() {
            Some(Open::Block(depth, doc)) => {
                let doc = *doc;
                if block(c, depth, doc, false) {
                    state.open.pop();
                }
                continue;
            }
            Some(Open::Template) => {
                if c.looking_at("${") {
                    c.put_len(2, SpecialChar);
                    state.open.push(Open::Field);
                    state.divides = false;
                } else if b == b'`' {
                    c.put_len(1, VerbatimString);
                    state.open.pop();
                    state.divides = true;
                } else if b == b'\\' {
                    escape(c);
                } else {
                    c.put_len(1, VerbatimString);
                }
                continue;
            }
            Some(Open::Text(quote)) => {
                if b == *quote {
                    c.put_len(1, String);
                    state.open.pop();
                    state.divides = true;
                } else if b == b'\\' {
                    escape(c);
                } else {
                    c.put_len(1, String);
                }
                continue;
            }
            _ => {}
        }
        if c.looking_at("//") {
            if c.looking_at("//BEGIN") || c.looking_at("//END") {
                c.put(c.s.len(), RegionMarker, PLAIN);
            } else if c.looking_at("//!") || (c.looking_at("///") && c.peek(3) != b'/') {
                c.doc_comment(c.s.len());
            } else {
                c.comment(c.s.len(), Comment);
            }
            continue;
        }
        if c.looking_at("/*") {
            let doc = c.peek(2) == b'!' || (c.peek(2) == b'*' && !matches!(c.peek(3), b'*' | b'/'));
            c.put_len(2, Comment);
            state.open.push(Open::Block(1, doc));
            continue;
        }
        if c.looking_at("#!") && c.i == 0 {
            c.put(c.s.len(), Comment, PLAIN);
            continue;
        }
        if is_start(b) || b == b'$' {
            name(typed, &mut typing, state, c);
            continue;
        }
        if b.is_ascii_digit() || (b == b'.' && c.peek(1).is_ascii_digit()) {
            number(c);
            state.divides = true;
            continue;
        }
        let mut divides = false;
        match b {
            b'"' | b'\'' => {
                c.put_len(1, String);
                state.open.push(Open::Text(b));
            }
            b'`' => {
                c.put_len(1, VerbatimString);
                state.open.push(Open::Template);
            }
            b'/' if !state.divides => regex(c),
            b'{' => {
                state.open.push(Open::Brace);
                c.i += 1;
                typing = false;
            }
            b'}' => {
                match state.open.pop() {
                    Some(Open::Field) => {
                        c.put_len(1, SpecialChar);
                        continue;
                    }
                    Some(Open::Brace) | None => {}
                    Some(other) => state.open.push(other),
                }
                c.i += 1;
            }
            b')' | b']' => {
                divides = true;
                c.i += 1;
            }
            b' ' | b'\t' => {
                divides = state.divides;
                c.i += 1;
            }
            b'(' | b'[' | b'#' | b'@' => c.i += 1,
            b'=' if c.peek(1) == b'>' => {
                c.put_len(2, Keyword);
                typing = false;
            }
            b':' => {
                c.put_len(1, Operator);
                typing = typed;
            }
            b'.' if is_start(c.peek(1)) || c.peek(1) == b'$' => {
                c.put_len(1, Operator);
                member(c, "");
                divides = true;
            }
            _ if b.is_ascii_punctuation() => {
                if matches!(b, b'=' | b';' | b',') {
                    typing = false;
                }
                c.put_len(1, Operator);
            }
            _ => c.i += 1,
        }
        state.divides = divides;
    }
    if c.s.last() != Some(&b'\\') && matches!(state.open.last(), Some(Open::Text(_))) {
        state.open.pop();
    }
}

fn name(typed: bool, typing: &mut bool, state: &mut State, c: &mut Cursor<'_>) {
    let end = name_end(c, c.i);
    let word = &c.s[c.i..end];
    let next = c.skip_spaces(end);
    let (after, following) = (c.at(next), c.at(next + 1));
    let called = after == b'(';
    // `name:` in an object, but not the middle of `a ? b : c`.
    let key = after == b':' && matches!(state.open.last(), Some(Open::Brace)) && !c.s[..c.i].contains(&b'?');
    state.divides = false;
    if *typing && listed(TS_TYPES, word) {
        c.put(end, DataType, PLAIN);
    } else if key && !listed(KEYWORDS, word) && word != b"default" {
        c.put(end, if typed { Normal } else { DataType }, PLAIN);
    } else if listed(CONTROL, word) || (word == b"default" && after == b':') {
        c.put(end, ControlFlow, PLAIN);
    } else if listed(KEYWORDS, word) {
        c.put(end, Keyword, PLAIN);
        let from = c.skip_spaces(c.i);
        if word == b"function" && c.at(name_end(c, from)) == b'(' {
            c.i = from;
            c.put(name_end(c, from), Function, PLAIN);
        }
    } else if listed(RESERVED, word) || (typed && (word == b"constructor" || listed(TS_RESERVED, word) && !called)) {
        c.put(end, Keyword, SLANTED);
    } else if listed(VALUES, word) {
        c.put(end, Keyword, PLAIN);
        state.divides = true;
    } else if listed(MODULE, word) || (typed && matches!(word, b"namespace" | b"module")) {
        c.put(end, Import, PLAIN);
        *typing = typed && word == b"as";
    } else if typed && matches!(word, b"keyof" | b"infer" | b"is" | b"asserts" | b"awaited") {
        c.put(end, Keyword, PLAIN);
    } else if listed(CLASSES, word) {
        c.put(end, BuiltIn, PLAIN);
        state.divides = true;
        if c.peek(0) == b'.' && is_start(c.peek(1)) {
            c.put_len(1, Operator);
            member(c, if listed(KNOWN, word) { MEMBERS } else { "" });
        }
    } else if called {
        c.put(end, if listed(FUNCTIONS, word) { Preprocessor } else { Function }, PLAIN);
    } else if after == b'`' {
        c.put(end, Function, PLAIN);
    } else if listed(CONSTANTS, word) && word.len() > 1 {
        c.put(end, Constant, PLAIN);
        state.divides = true;
    } else {
        c.i = end;
        state.divides = true;
        // `a?.b` and `a!.b`
        if matches!(after, b'?' | b'!') && following == b'.' {
            c.i = next;
            c.put_len(1, Operator);
        }
    }
}

/// The name after a `.`; `known` lists the methods of the object before it, if it is a built-in one.
fn member(c: &mut Cursor<'_>, known: &str) {
    let end = name_end(c, c.i);
    let word = &c.s[c.i..end];
    let called = c.at(c.skip_spaces(end)) == b'(';
    if !known.is_empty() && listed(CONSTANTS, word) {
        c.put(end, Constant, PLAIN);
    } else if listed(known, word) {
        c.put(end, Function, SLANTED);
    } else if (!known.is_empty() && listed(PROPERTIES, word)) || matches!(word, b"length" | b"prototype" | b"__proto__") || (word == b"constructor" && !called) {
        c.put(end, Attribute, SLANTED);
    } else {
        c.put(end, if called { Function } else { Attribute }, PLAIN);
    }
}

fn number(c: &mut Cursor<'_>) {
    let digits: Option<fn(u8) -> bool> = match c.peek(1) {
        b'x' | b'X' if c.peek(0) == b'0' => Some(|b| b.is_ascii_hexdigit()),
        b'o' | b'O' if c.peek(0) == b'0' => Some(|b| matches!(b, b'0'..=b'7')),
        b'b' | b'B' if c.peek(0) == b'0' => Some(|b| matches!(b, b'0' | b'1')),
        _ => None,
    };
    let end = digits.map_or_else(|| c.decimal_end(b'_'), |ok| c.i + 2 + c.digits(c.i + 2, b'_', ok));
    c.put(end, Number, PLAIN);
    if c.word() == b"n" {
        c.i += 1;
    }
    c.put(name_end(c, c.i), Error, PLAIN);
}

fn escape(c: &mut Cursor<'_>) {
    if c.i + 1 == c.s.len() {
        return c.put_len(1, SpecialChar);
    }
    if b"0bfnrtv".contains(&c.peek(1)) {
        c.put_len(1, SpecialChar);
        return c.put(c.i + 1, SpecialChar, BOLD);
    }
    let n = c.escape(b"");
    c.put_len(n.max(2), SpecialChar);
}

/// A regular expression up to its closing slash and flags.
fn regex(c: &mut Cursor<'_>) {
    c.put_len(1, SpecialString);
    while !c.done() {
        match c.peek(0) {
            b'/' => return c.put(c.word_end(c.i + 1), SpecialString, PLAIN),
            b'\\' => c.put_len(2, SpecialChar),
            b'[' => {
                while !c.done() && c.peek(0) != b']' {
                    c.put_len(if c.peek(0) == b'\\' { 2 } else { 1 }, SpecialChar);
                }
                c.put_len(1, SpecialChar);
            }
            b if b"?+*()|{}^$".contains(&b) => c.put_len(1, SpecialChar),
            _ => c.put_len(1, SpecialString),
        }
    }
}
