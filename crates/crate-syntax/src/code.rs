//! Highlighters for Rust, C, C++, Python, TOML and JSON. Each reads a line at a time and gives every
//! word the style that Kate gives it.

use crate::text::{is_start, is_word, listed, Cursor, PLAIN, SLANTED};
use crate::{LangId, Style, BOLD};
use Style::*;

/// What is still open at the end of a line.
#[derive(Clone, Debug, PartialEq)]
pub enum Open {
    /// Block comment: its depth, and whether it documents.
    Block(usize, bool),
    RustString,
    RustRaw(usize),
    /// `#[`, `fn` and `type`, each up to where it ends.
    RustAttribute,
    RustName(&'static [u8]),
    CppRaw(Vec<u8>),
    /// A string or a preprocessor line that goes on after a backslash.
    CString,
    Preprocessor,
    Define,
    /// Code left out with `#if 0`, and the `#if`s inside it.
    Skipped(usize),
    Bracket(u8),
    /// Quote, whether three of them end it, and its kind.
    Python(u8, bool, Py),
    PythonField,
    /// In a table or array: the bracket, and whether a value comes next.
    Json(u8, bool),
    TomlText(u8),
    TomlArray,
    TomlTable,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Py {
    Doc,
    Text,
    Format,
    Raw,
    RawFormat,
    Bytes,
}

pub fn line(lang: LangId, stack: &mut Vec<Open>, c: &mut Cursor<'_>) {
    match lang {
        LangId::Rust => rust(stack, c),
        LangId::C | LangId::Cpp => c_family(lang == LangId::Cpp, stack, c),
        LangId::Python => python(stack, c),
        LangId::Toml => toml(stack, c),
        LangId::Json => json(stack, c),
        _ => {}
    }
}

/// The rest of a block comment. True when it ended in this line.
pub fn block(c: &mut Cursor<'_>, depth: &mut usize, doc: bool, nested: bool) -> bool {
    let mut end = c.i;
    while end < c.s.len() {
        if c.s[end..].starts_with(b"*/") {
            end += 2;
            *depth -= 1;
            if *depth == 0 {
                break;
            }
        } else if nested && c.s[end..].starts_with(b"/*") {
            end += 2;
            *depth += 1;
        } else {
            end += 1;
        }
    }
    if doc {
        c.doc_comment(end);
    } else {
        c.comment(end, Comment);
    }
    *depth == 0
}

fn rust(stack: &mut Vec<Open>, c: &mut Cursor<'_>) {
    const KEYWORDS: &str = "abstract alignof as async await become box const crate default do dyn enum extern final fn impl in let macro mod move mut offsetof override priv proc pub pure ref self sizeof static struct super trait try type typeof union unsafe unsized use virtual where yield";
    const CONTROL: &str = "break continue else for if loop match return while";
    const TYPES: &str = "Box Option Path PathBuf Result Self String Vec bool char f32 f64 i128 i16 i32 i64 i8 isize str u128 u16 u32 u64 u8 usize DIR FILE c_char c_double c_float c_int c_long c_longlong c_schar c_short c_uchar c_uint c_ulong c_ulonglong c_ushort c_void clock_t dev_t dirent fpos_t ino_t intptr_t mode_t off_t pid_t ptrdiff_t size_t ssize_t time_t uintptr_t";
    const CONSTANTS: &str = "Cons DIGITS EPSILON Err Failure INFINITY MAIN_SEPARATOR MANTISSA_DIGITS MAX MAX_10_EXP MAX_EXP MIN MIN_10_EXP MIN_EXP MIN_POSITIVE NAN NEG_INFINITY Nil None ONCE_INIT Ok RADIX REPLACEMENT_CHARACTER Some Success UNICODE_VERSION UNIX_EPOCH false true BUFSIZ EOF EXIT_FAILURE EXIT_SUCCESS FILENAME_MAX FOPEN_MAX F_OK O_APPEND O_CREAT O_EXCL O_RDONLY O_RDWR O_TRUNC O_WRONLY RAND_MAX R_OK SEEK_CUR SEEK_END SEEK_SET STDERR_FILENO STDIN_FILENO STDOUT_FILENO TMP_MAX W_OK X_OK";
    const TRAITS: &str = "Add AddAssign Alloc Any AsMut AsRef AsSlice Binary BitAnd BitAndAssign BitOr BitOrAssign BitXor BitXorAssign Borrow BorrowMut BufRead BuildHasher CharExt Clone CoerceUnsized Copy Debug Decodable Default Deref DerefMut DispatchFromDyn Display Div DivAssign DoubleEndedIterator Drop Encodable Eq Error ExactSizeIterator Extend FixedSizeArray Fn FnBox FnMut FnOnce From FromIterator FromPrimitive FromStr FusedIterator Future Generator GlobalAlloc Hash Hasher Index IndexMut Into IntoIterator Iterator IteratorExt LowerExp LowerHex Mul MulAssign MultiSpan MutPtrExt Neg Not Octal Ord PartialEq PartialOrd Pattern Pointer Product PtrExt Rand RangeBounds Read RefUnwindSafe Rem RemAssign Seek Send Shl ShlAssign Shr ShrAssign Sized SliceConcatExt SliceExt SliceIndex Step Str StrExt Sub SubAssign Sum Sync TDynBenchFn Termination ToOwned ToSocketAddrs ToString TrustedLen Try TryFrom TryInto Unpin Unsize UnwindSafe UpperExp UpperHex Write";
    while !c.done() {
        let mut other = Normal;
        match stack.last_mut() {
            Some(Open::Block(depth, _)) => {
                if block(c, depth, false, true) {
                    stack.pop();
                }
                continue;
            }
            Some(Open::RustString) => {
                match c.peek(0) {
                    b'"' => {
                        c.put_len(1, String);
                        stack.pop();
                    }
                    b'\\' => {
                        let n = c.escape(b"trn0'\"\\");
                        // A backslash at the end only joins the lines.
                        if n == 0 && c.i + 1 < c.s.len() { c.put_len(1, SpecialChar); c.put_len(1, Error) } else { c.put_len(n.max(1), SpecialChar) }
                    }
                    _ => c.put_len(1, String),
                }
                continue;
            }
            Some(&mut Open::RustRaw(hashes)) => {
                let closes = |i: usize| c.at(i) == b'"' && (1..=hashes).all(|n| c.at(i + n) == b'#');
                match (c.i..c.s.len()).find(|&i| closes(i)) {
                    Some(end) => {
                        c.put(end + 1 + hashes, String, PLAIN);
                        stack.pop();
                    }
                    None => c.put(c.s.len(), String, PLAIN),
                }
                continue;
            }
            Some(Open::RustName(ends)) => {
                if c.looking_at("//") || c.looking_at("/*") {
                } else if ends.contains(&c.peek(0)) {
                    stack.pop();
                } else {
                    c.i += 1;
                    continue;
                }
            }
            Some(Open::RustAttribute) => {
                if c.peek(0) == b']' {
                    c.put_len(1, Attribute);
                    stack.pop();
                    continue;
                }
                other = Attribute;
            }
            _ => {}
        }
        let b = c.peek(0);
        let word_end = c.word_end(c.i);
        match b {
            b'/' if c.peek(1) == b'/' => c.comment(c.s.len(), Comment),
            b'/' if c.peek(1) == b'*' => {
                c.put_len(2, Comment);
                stack.push(Open::Block(1, false));
            }
            b'"' => {
                c.put_len(1, String);
                stack.push(Open::RustString);
            }
            b'b' if c.peek(1) == b'"' => {
                c.put_len(2, String);
                stack.push(Open::RustString);
            }
            b'b' | b'r' if raw_string(c).is_some() => {
                let (len, hashes) = raw_string(c).unwrap_or_default();
                c.put_len(len, String);
                stack.push(Open::RustRaw(hashes));
            }
            b'b' if c.peek(1) == b'\'' => {
                c.put_len(1, Char);
                character(c);
            }
            b'\'' => {
                let end = c.word_end(c.i + 1);
                if is_start(c.peek(1)) && c.at(end) != b'\'' { c.put(end, Others, PLAIN) } else { character(c) }
            }
            b'#' if c.peek(1) == b'[' || c.looking_at("#![") => {
                c.put_len(if c.peek(1) == b'[' { 2 } else { 3 }, Attribute);
                stack.push(Open::RustAttribute);
            }
            b'r' if c.peek(1) == b'#' && is_start(c.peek(2)) => {
                c.put_len(2, Annotation);
                c.put(c.word_end(c.i), other, PLAIN);
            }
            b'0'..=b'9' => {
                let radix: Option<fn(u8) -> bool> = match c.peek(1) {
                    b'x' if b == b'0' => Some(|b| b.is_ascii_hexdigit()),
                    b'o' if b == b'0' => Some(|b| matches!(b, b'0'..=b'7')),
                    b'b' if b == b'0' => Some(|b| matches!(b, b'0' | b'1')),
                    _ => None,
                };
                let mut end = match radix {
                    Some(ok) => {
                        let mut end = c.i + 2;
                        while ok(c.at(end)) || c.at(end) == b'_' {
                            end += 1;
                        }
                        end
                    }
                    // `1..2` is a range and `1.max(2)` a call.
                    None if c.at(word_end) == b'.' && !c.at(word_end + 1).is_ascii_digit() => word_end,
                    None => c.decimal_end(b'_'),
                };
                if matches!(c.at(end), b'i' | b'u' | b'f' | b'_') {
                    end = c.word_end(end);
                }
                if is_word(c.at(end)) { c.put(c.word_end(end), Error, PLAIN) } else { c.put(end, Number, PLAIN) }
            }
            _ if is_start(b) => {
                let word = c.word();
                if listed(CONTROL, word) {
                    c.put(word_end, ControlFlow, PLAIN);
                } else if listed(KEYWORDS, word) {
                    c.put(word_end, Keyword, PLAIN);
                    match word {
                        b"fn" => stack.push(Open::RustName(b"(<")),
                        b"type" => stack.push(Open::RustName(b"=<;")),
                        _ => {}
                    }
                } else if listed(TYPES, word) {
                    c.put(word_end, DataType, PLAIN);
                } else if listed(CONSTANTS, word) {
                    c.put(word_end, Constant, PLAIN);
                } else if listed(TRAITS, word) {
                    c.put(word_end, BuiltIn, PLAIN);
                } else if c.at(word_end) == b':' && c.at(word_end + 1) == b':' {
                    c.put(word_end + 2, Preprocessor, PLAIN);
                } else if c.at(word_end) == b'!' {
                    c.put(word_end + 1, Preprocessor, PLAIN);
                } else {
                    c.put(word_end, other, PLAIN);
                }
            }
            b':' if c.peek(1) == b':' && !matches!(c.peek(2), 0 | b' ' | b'\t' | b':') => c.put_len(2, Preprocessor),
            b'[' | b']' => c.i += 1,
            _ if b"{};,.@~:$?=><&-+|*!/^%".contains(&b) => c.put_len(1, Operator),
            _ => c.put_len(1, other),
        }
    }
}

/// Length of the opening of a raw string here, and its number of `#`.
fn raw_string(c: &Cursor<'_>) -> Option<(usize, usize)> {
    let start = usize::from(c.peek(0) == b'b');
    if c.peek(start) != b'r' {
        return None;
    }
    let hashes = (0..).take_while(|n| c.peek(start + 1 + n) == b'#').count();
    (c.peek(start + 1 + hashes) == b'"').then_some((start + hashes + 2, hashes))
}

/// `'a'` or `'\n'`.
fn character(c: &mut Cursor<'_>) {
    let end = c.quoted_end(b'\'');
    if c.at(end - 1) != b'\'' || end < c.i + 3 {
        return c.put_len(1, Char);
    }
    c.put_len(1, Char);
    let inside = if c.peek(0) == b'\\' { SpecialChar } else { Char };
    c.put(end - 1, inside, PLAIN);
    c.put_len(1, Char);
}

fn c_family(cpp: bool, stack: &mut Vec<Open>, c: &mut Cursor<'_>) {
    const CONTROL: &str = "break case catch co_await co_return co_yield continue default do else for goto if return switch throw try while";
    const KEYWORDS: &str = "alignas alignof and and_eq asm auto bitand bitor class compl concept const_cast consteval constexpr constinit decltype delete dynamic_cast enum explicit export false final friend import inline module namespace new noexcept not not_eq nullptr operator or or_eq override private protected public reinterpret_cast requires sizeof static_assert static_cast struct template this true typedef typeid typename union using virtual xor xor_eq";
    const TYPES: &str = "FILE bool char char16_t char32_t char8_t double float fpos_t int int16_t int32_t int64_t int8_t int_fast16_t int_fast32_t int_fast64_t int_fast8_t int_least16_t int_least32_t int_least64_t int_least8_t intmax_t intptr_t long ptrdiff_t short sig_atomic_t signed size_t ssize_t time_t uint16_t uint32_t uint64_t uint8_t uint_fast16_t uint_fast32_t uint_fast64_t uint_fast8_t uint_least16_t uint_least32_t uint_least64_t uint_least8_t uintmax_t uintptr_t unsigned va_list void wchar_t wint_t";
    const MODIFIERS: &str = "const extern mutable register static thread_local volatile";
    const MACROS: &str = "_Pragma __DATE__ __FILE__ __LINE__ __STDC_HOSTED__ __STDC_VERSION__ __STDC__ __TIME__ __cplusplus __func__ __has_cpp_attribute __has_include assert __VA_ARGS__ __VA_OPT__ __GNUC__ __GNUC_MINOR__ __linux__ __unix__ __APPLE__ __x86_64__ __i386__ __BYTE_ORDER__ __COUNTER__ __OPTIMIZE__ _GNU_SOURCE _FORTIFY_SOURCE";
    const C_CONTROL: &str = "break case continue default do else for goto if return switch while";
    const C_KEYWORDS: &str = "_Alignas _Alignof _Atomic _Noreturn _Static_assert _Thread_local alignas alignof auto constexpr enum extern false inline nullptr sizeof static_assert struct true typedef typeof typeof_unqual union";
    const C_TYPES: &str = "_BitInt _Bool _Complex _Decimal128 _Decimal32 _Decimal64 _Generic _Imaginary complex const imaginary max_align_t register restrict static thread_local volatile";
    const GNU: &str = "__alignof__ __asm__ __complex__ __const__ __extension__ __imag__ __inline__ __label__ __real__ __restrict __restrict__ __thread __typeof__ __attribute__ __declspec";
    const DIRECTIVES: &str = "include include_next ifdef ifndef if elif else endif elifdef elifndef cmakedefine cmakedefine01 define undef error line pragma warning embed";
    let hash = c.skip_spaces(0);
    let directive = (c.at(hash) == b'#').then(|| {
        let from = c.skip_spaces(hash + 1);
        (from, c.word_end(from))
    });
    // Whether the line goes on in the next one.
    let joined = c.s.last() == Some(&b'\\');

    if let Some(Open::Skipped(depth)) = stack.last_mut() {
        if let Some((from, to)) = directive {
            match &c.s[from..to] {
                b"if" | b"ifdef" | b"ifndef" => *depth += 1,
                b"endif" if *depth > 0 => *depth -= 1,
                b"endif" | b"else" | b"elif" if *depth == 0 => {
                    stack.pop();
                    c.put(to, Preprocessor, PLAIN);
                }
                _ => {}
            }
        }
        if c.i == 0 {
            return c.comment(c.s.len(), Comment);
        }
    } else if let Some((from, to)) = directive.filter(|_| !matches!(stack.last(), Some(Open::Block(..) | Open::CppRaw(_) | Open::CString))) {
        c.i = hash;
        c.put(from, Preprocessor, PLAIN);
        let word = &c.s[from..to];
        if !listed(DIRECTIVES, word) {
            c.put(c.s.len(), Error, PLAIN);
        }
        c.put(to, Preprocessor, PLAIN);
        let rest = c.skip_spaces(to);
        match word {
            b"include" | b"include_next" => {
                c.put(rest, Preprocessor, PLAIN);
                let close = if c.peek(0) == b'<' { b'>' } else { b'"' };
                if matches!(c.peek(0), b'<' | b'"') {
                    if let Some(n) = c.s[c.i + 1..].iter().position(|&b| b == close) {
                        c.put_len(n + 2, Import);
                    }
                }
                stack.push(Open::Preprocessor);
            }
            b"define" | b"undef" => {
                c.put(c.word_end(rest), Preprocessor, PLAIN);
                stack.push(Open::Define);
            }
            b"if" if matches!(c.s[rest..].trim_ascii_end(), b"0" | b"false") => {
                c.put(c.s.len(), Preprocessor, PLAIN);
                stack.push(Open::Skipped(0));
                return;
            }
            _ => stack.push(Open::Preprocessor),
        }
    }

    while !c.done() {
        let other = if stack.contains(&Open::Define) { Preprocessor } else { Normal };
        match stack.last_mut() {
            Some(Open::Block(depth, doc)) => {
                let doc = *doc;
                if block(c, depth, doc, false) {
                    stack.pop();
                }
                continue;
            }
            Some(Open::CString) => {
                match c.peek(0) {
                    b'"' => {
                        c.put_len(1, String);
                        stack.pop();
                        if cpp && matches!(c.word(), b"s" | b"sv") {
                            c.put(c.word_end(c.i), BuiltIn, PLAIN);
                        } else if cpp && c.peek(0) == b'_' {
                            c.put(c.word_end(c.i), Operator, PLAIN);
                        }
                    }
                    b'\\' if c.i + 1 == c.s.len() => c.put_len(1, Operator),
                    b'\\' => match c.escape(b"abefnrtv?'\"\\") {
                        0 => c.put_len(2, Error),
                        n => c.put_len(n, SpecialChar),
                    },
                    b'{' | b'}' if cpp && c.peek(1) == c.peek(0) => c.put_len(2, SpecialChar),
                    b'%' | b'{' => {
                        let n = c.printf().max(if cpp { c.field() } else { 0 });
                        c.put_len(n.max(1), if n > 0 { SpecialChar } else { String });
                    }
                    _ => c.put_len(1, String),
                }
                continue;
            }
            Some(Open::CppRaw(end)) => {
                let end = end.clone();
                if c.s[c.i..].starts_with(&end) {
                    c.put_len(end.len(), String);
                    stack.pop();
                } else {
                    let n = c.printf().max(c.field());
                    c.put_len(n.max(1), if n > 0 { SpecialChar } else { VerbatimString });
                }
                continue;
            }
            _ => {}
        }
        let b = c.peek(0);
        if c.looking_at("//") {
            if c.first() && (c.looking_at("//BEGIN") || c.looking_at("//END")) {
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
            stack.push(Open::Block(1, doc));
            continue;
        }
        if stack.last() == Some(&Open::Preprocessor) {
            let end = (c.i + 1..c.s.len()).find(|&i| c.at(i) == b'/').unwrap_or(c.s.len());
            c.put(end, Preprocessor, PLAIN);
            continue;
        }
        // `L"..."`, `u8R"(...)"` and the like.
        let prefix = ["u8", "u", "U", "L", ""].iter().find(|p| c.looking_at(p) && matches!(c.peek(p.len()), b'"' | b'\'' | b'R')).map(|p| p.len());
        if let Some(n) = prefix {
            match c.peek(n) {
                b'R' if cpp && c.peek(n + 1) == b'"' => {
                    if let Some(len) = c.s[c.i + n + 2..].iter().position(|&b| b == b'(').filter(|len| *len <= 16) {
                        let name = &c.s[c.i + n + 2..c.i + n + 2 + len];
                        let end = [b")", name, b"\""].concat();
                        c.put_len(n + 3 + len, String);
                        stack.push(Open::CppRaw(end));
                        continue;
                    }
                }
                b'"' => {
                    c.put_len(n + 1, String);
                    stack.push(Open::CString);
                    continue;
                }
                b'\'' => {
                    c.put_len(n, Char);
                    character(c);
                    continue;
                }
                _ => {}
            }
        }
        match b {
            b'0'..=b'9' => c_number(c, cpp),
            b'.' if c.peek(1).is_ascii_digit() => c_number(c, cpp),
            b'[' if c.peek(1) == b'[' => {
                c.put_len(2, Operator);
                let end = c.s[c.i..].windows(2).position(|w| w == b"]]").map_or(c.s.len(), |n| c.i + n);
                while c.i < end {
                    let to = c.word_end(c.i).min(end);
                    if to > c.i { c.put(to, Attribute, SLANTED) } else if c.peek(0) == b' ' { c.i += 1 } else { c.put_len(1, Operator) }
                }
                c.put_len(2, Operator);
            }
            _ if is_start(b) => {
                let (word, end) = (c.word(), c.word_end(c.i));
                let scoped = c.at(end) == b':' && c.at(end + 1) == b':';
                let style = if listed(if cpp { CONTROL } else { C_CONTROL }, word) {
                    ControlFlow
                } else if listed(if cpp { KEYWORDS } else { C_KEYWORDS }, word) {
                    Keyword
                } else if listed(TYPES, word) || (!cpp && listed(C_TYPES, word)) {
                    DataType
                } else if cpp && listed(MODIFIERS, word) {
                    Attribute
                } else if listed(MACROS, word) {
                    Others
                } else if listed(GNU, word) {
                    c.put(end, Extension, SLANTED);
                    continue;
                } else if word.starts_with(b"__builtin_") || word.starts_with(b"__atomic_") || word.starts_with(b"__sync_") {
                    Function
                } else if !cpp {
                    other
                } else if scoped && matches!(word, b"std" | b"boost" | b"detail" | b"details" | b"aux" | b"internals") {
                    // The whole qualified name.
                    let mut end = end + 2;
                    loop {
                        end = c.word_end(end);
                        if c.at(end) != b':' || c.at(end + 1) != b':' {
                            break;
                        }
                        end += 2;
                    }
                    let style = match word {
                        b"std" => BuiltIn,
                        b"boost" => Extension,
                        _ => Internal,
                    };
                    c.put(end, style, PLAIN);
                    continue;
                } else {
                    cpp_name(word, other)
                };
                c.put(end, style, PLAIN);
            }
            b'\\' if c.i + 1 == c.s.len() => c.put_len(1, Operator),
            b'$' | b'@' | b'`' if cpp => c.put_len(1, Error),
            b'#' if other == Normal => c.put(c.s.len(), Error, PLAIN),
            b' ' | b'\t' => c.i += 1,
            _ if b.is_ascii_punctuation() => c.put_len(1, Operator),
            _ => c.put_len(1, other),
        }
    }
    if !joined {
        while matches!(stack.last(), Some(Open::CString | Open::Preprocessor | Open::Define)) {
            stack.pop();
        }
        // A comment that began on a preprocessor line ends the directive.
        if matches!(stack.last(), Some(Open::Block(..))) {
            stack.retain(|open| !matches!(open, Open::Preprocessor | Open::Define));
        }
    }
}

/// Names that tell what they are by how they are written.
fn cpp_name(word: &[u8], other: Style) -> Style {
    let capitals = |w: &[u8]| w.iter().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_');
    if (word[0] == b'_' && word.len() > 1) || word.ends_with(b"__") {
        Internal
    } else if word.len() > 2 && (word.starts_with(b"m_") || word.starts_with(b"g_") || word.starts_with(b"s_")) {
        Variable
    } else if word[0].is_ascii_lowercase() && word.ends_with(b"_") {
        Variable
    } else if word.len() > 2 && word[0].is_ascii_uppercase() && capitals(word) {
        Normal
    } else if word.len() > 2 && (word.ends_with(b"_t") || word.ends_with(b"_type")) {
        DataType
    } else {
        other
    }
}

fn c_number(c: &mut Cursor<'_>, cpp: bool) {
    let hex: fn(u8) -> bool = |b| b.is_ascii_hexdigit();
    let end = match c.peek(1) {
        b'x' | b'X' if c.peek(0) == b'0' => {
            let mut end = c.i + 2 + c.digits(c.i + 2, b'\'', hex);
            if c.at(end) == b'.' {
                end += 1 + c.digits(end + 1, b'\'', hex);
            }
            if matches!(c.at(end), b'p' | b'P') {
                let sign = usize::from(matches!(c.at(end + 1), b'+' | b'-'));
                end += 1 + sign + c.digits(end + 1 + sign, b'\'', |b| b.is_ascii_digit());
            }
            end
        }
        b'b' | b'B' if c.peek(0) == b'0' => c.i + 2 + c.digits(c.i + 2, b'\'', |b| matches!(b, b'0' | b'1')),
        _ => c.decimal_end(b'\''),
    };
    c.put(end, Number, PLAIN);
    let (suffix, end) = (c.word(), c.word_end(c.i));
    const SUFFIXES: &str = "u l ll ul ull lu llu z uz zu f f16 f32 f64 f128 bf16 wb uwb wbu df dd dl i if il min ms us ns s h y d";
    if suffix.is_empty() {
    } else if listed(SUFFIXES, &suffix.to_ascii_lowercase()) {
        c.put(end, BuiltIn, PLAIN);
    } else {
        c.put(end, if cpp && suffix[0] == b'_' { Operator } else { Error }, PLAIN);
    }
}

fn python(stack: &mut Vec<Open>, c: &mut Cursor<'_>) {
    const CONTROL: &str = "assert async await break continue elif else except finally for if pass raise return try while with yield";
    const KEYWORDS: &str = "class def del global lambda nonlocal and in is not or";
    const VARIABLES: &str = "Ellipsis False None NotImplemented True __all__ __class__ __debug__ __file__ __name__ __qualname__ __slots__ self";
    const FUNCTIONS: &str = "__import__ abs aiter all anext any apply ascii basestring bin bool breakpoint buffer bytearray bytes callable chr classmethod cmp coerce compile complex delattr dict dir divmod enumerate eval exec execfile file filter float format frozenset getattr globals hasattr hash help hex id input int intern isinstance issubclass iter len list locals long map max memoryview min next object oct open ord pow print property range raw_input reduce reload repr reversed round set setattr slice sorted staticmethod str sum super tuple type unichr unicode vars xrange zip";
    const OVERLOADS: &str = "abs add aenter aexit aiter and anext await bool buffer bytes call ceil class_getitem cmp coerce complex contains del delattr delete delitem delslice dir div divmod enter eq exit float floor floordiv format ge get getattr getattribute getitem getslice gt hash hex iadd iand idiv ifloordiv ilshift imatmul imod imul index init init_subclass instancecheck int invert ior ipow irshift isub iter itruediv ixor le len length_hint long lshift lt match_args matmul missing mod mul ne neg new next nonzero oct or pos pow prepare radd rand rcmp rdiv rdivmod release_buffer repr reversed rfloordiv rlshift rmatmul rmod rmul ror round rpow rrshift rshift rsub rtruediv rxor set set_name setattr setitem setslice str sub subclasscheck truediv trunc unicode xor";
    const ERRORS: &str = "GeneratorExit KeyboardInterrupt StopAsyncIteration StopIteration SystemExit Exception BaseException Warning";
    while !c.done() {
        let b = c.peek(0);
        if let Some(&Open::Python(quote, triple, kind)) = stack.last() {
            let (text, code) = match kind {
                Py::Doc => (Comment, SpecialChar),
                Py::Text | Py::Bytes => (String, SpecialChar),
                Py::Format => (SpecialString, SpecialChar),
                Py::Raw | Py::RawFormat => (VerbatimString, SpecialChar),
            };
            let raw = matches!(kind, Py::Raw | Py::RawFormat);
            if b == quote && (!triple || (c.peek(1) == quote && c.peek(2) == quote)) {
                c.put_len(if triple { 3 } else { 1 }, text);
                stack.pop();
            } else if b == b'\\' && raw {
                match c.peek(1) {
                    b'd' | b'D' | b's' | b'S' | b'w' | b'W' => c.put(c.i + 2, Extension, crate::LIGHT),
                    b'b' | b'B' | b'A' | b'Z' => c.put_len(2, Number),
                    _ => c.put_len(2, code),
                }
            } else if b == b'\\' {
                match c.escape(b"\\'\"abfnrtv") {
                    0 if c.i + 1 == c.s.len() => c.put_len(1, Operator),
                    0 => c.put_len(2, Error),
                    n => c.put_len(n, code),
                }
            } else if matches!(kind, Py::Format | Py::RawFormat) && matches!(b, b'{' | b'}') {
                if c.peek(1) == b {
                    c.put_len(2, code);
                } else if b == b'{' {
                    c.put_len(1, code);
                    stack.push(Open::PythonField);
                } else {
                    c.put_len(1, Error);
                }
            } else if raw && kind == Py::Raw && b"[]()|*+?^$.".contains(&b) {
                let (style, font) = match b {
                    b'[' | b']' => (Preprocessor, PLAIN),
                    b'(' | b')' => (Keyword, PLAIN),
                    b'|' => (ControlFlow, PLAIN),
                    b'^' | b'$' | b'.' => (Number, PLAIN),
                    _ => (Operator, PLAIN),
                };
                c.put(c.i + 1, style, font);
                if b == b'[' {
                    let end = c.s[c.i..].iter().skip(1).position(|&b| b == b']' || b == quote).map_or(c.s.len(), |n| c.i + 1 + n);
                    c.put(end, Preprocessor, PLAIN);
                }
            } else if kind == Py::Text && matches!(b, b'%' | b'{' | b'}') {
                let n = if matches!(b, b'{' | b'}') && c.peek(1) == b { 2 } else { c.printf().max(c.field()) };
                c.put_len(n.max(1), if n > 0 { code } else { text });
            } else if kind == Py::Doc {
                let end = c.s[c.i..].iter().position(|&b| b == quote || b == b'\\').map_or(c.s.len(), |n| c.i + n);
                c.comment(end.max(c.i + 1), Comment);
            } else {
                c.put_len(1, text);
            }
            continue;
        }
        if stack.last() == Some(&Open::PythonField) && matches!(b, b'}' | b':' | b'!') && c.peek(1) != b'=' {
            let end = c.s[c.i..].iter().position(|&b| b == b'}').map_or(c.s.len(), |n| c.i + n + 1);
            c.put(end, SpecialChar, PLAIN);
            stack.pop();
            continue;
        }
        let letters = c.s[c.i..].iter().take(3).take_while(|b| b"rRbBuUfFtT".contains(b)).count();
        if letters < 3 && matches!(c.peek(letters), b'\'' | b'"') {
            let quote = c.peek(letters);
            let triple = c.peek(letters + 1) == quote && c.peek(letters + 2) == quote;
            let has = |l: u8| c.s[c.i..c.i + letters].iter().any(|b| b.to_ascii_lowercase() == l);
            let (raw, format) = (has(b'r'), has(b'f') || has(b't'));
            let kind = if c.first() && !format && !has(b'b') && stack.is_empty() {
                Py::Doc
            } else if raw && format {
                Py::RawFormat
            } else if raw {
                Py::Raw
            } else if format {
                Py::Format
            } else if has(b'b') {
                Py::Bytes
            } else {
                Py::Text
            };
            let style = match kind {
                Py::Doc => Comment,
                Py::Format => SpecialString,
                Py::Raw | Py::RawFormat => VerbatimString,
                _ => String,
            };
            c.put_len(letters + if triple { 3 } else { 1 }, style);
            stack.push(Open::Python(quote, triple, kind));
            continue;
        }
        match b {
            b'#' => c.comment(c.s.len(), Comment),
            b'(' | b'[' | b'{' => {
                stack.push(Open::Bracket(b));
                c.i += 1;
            }
            b')' | b']' | b'}' => {
                if matches!(stack.last(), Some(Open::Bracket(_))) {
                    stack.pop();
                }
                c.i += 1;
            }
            b'@' if c.first() && is_start(c.peek(1)) => {
                let mut end = c.i + 1;
                while is_word(c.at(end)) || c.at(end) == b'.' {
                    end += 1;
                }
                c.put(end, Attribute, PLAIN);
            }
            b'0'..=b'9' => python_number(c),
            b'.' if c.peek(1).is_ascii_digit() => python_number(c),
            _ if is_start(b) => {
                let (word, end) = (c.word(), c.word_end(c.i));
                let overload = word.strip_prefix(b"__").and_then(|w| w.strip_suffix(b"__"));
                let error = word[0].is_ascii_uppercase() && (listed(ERRORS, word) || PYTHON_ERRORS.contains(&word));
                let style = if listed(VARIABLES, word) {
                    Variable
                } else if listed(CONTROL, word) {
                    ControlFlow
                } else if listed(KEYWORDS, word) {
                    Keyword
                } else if matches!(word, b"match" | b"case") && c.first() && c.at(end) == b' ' && c.s.trim_ascii_end().ends_with(b":") {
                    ControlFlow
                } else if listed(FUNCTIONS, word) {
                    BuiltIn
                } else if matches!(word, b"as" | b"from" | b"import") {
                    // `yield from` steers the program too.
                    let yielded = word == b"from" && c.s[..c.i].trim_ascii_end().ends_with(b"yield");
                    if yielded { ControlFlow } else { Import }
                } else if error {
                    Preprocessor
                } else if overload.is_some_and(|w| listed(OVERLOADS, w)) {
                    Function
                } else if matches!(word, b"SIGNAL" | b"SLOT" | b"connect") {
                    Extension
                } else {
                    Normal
                };
                c.put(end, style, PLAIN);
            }
            _ if b"+*/%|=;<>!^&~-@\\".contains(&b) => c.put_len(1, Operator),
            b':' if c.peek(1) == b'=' => c.put_len(2, Operator),
            _ => c.i += 1,
        }
    }
    // Only a string with three quotes, or one after a backslash, goes on.
    while matches!(stack.last(), Some(Open::Python(_, false, _) | Open::PythonField)) && c.s.last() != Some(&b'\\') {
        if stack.last() == Some(&Open::PythonField) && stack.iter().any(|o| matches!(o, Open::Python(_, true, _))) {
            break;
        }
        stack.pop();
    }
}

const PYTHON_ERRORS: [&[u8]; 60] = [
    b"ArithmeticError", b"AssertionError", b"AttributeError", b"BlockingIOError", b"BrokenPipeError", b"BufferError",
    b"BytesWarning", b"ChildProcessError", b"ConnectionAbortedError", b"ConnectionError", b"ConnectionRefusedError",
    b"ConnectionResetError", b"DeprecationWarning", b"EOFError", b"EncodingWarning", b"EnvironmentError",
    b"FileExistsError", b"FileNotFoundError", b"FloatingPointError", b"FutureWarning", b"IOError", b"ImportError",
    b"ImportWarning", b"IndentationError", b"IndexError", b"InterruptedError", b"IsADirectoryError", b"KeyError",
    b"LookupError", b"MemoryError", b"ModuleNotFoundError", b"NameError", b"NotADirectoryError", b"NotImplementedError",
    b"OSError", b"OverflowError", b"PendingDeprecationWarning", b"PermissionError", b"ProcessLookupError",
    b"RecursionError", b"ReferenceError", b"ResourceWarning", b"RuntimeError", b"RuntimeWarning", b"StandardError",
    b"SyntaxError", b"SyntaxWarning", b"SystemError", b"TabError", b"TimeoutError", b"TypeError", b"UnboundLocalError",
    b"UnicodeDecodeError", b"UnicodeEncodeError", b"UnicodeError", b"UnicodeTranslateError", b"UnicodeWarning",
    b"UserWarning", b"ValueError", b"ZeroDivisionError",
];

fn python_number(c: &mut Cursor<'_>) {
    let digits: Option<fn(u8) -> bool> = match c.peek(1) {
        b'x' | b'X' if c.peek(0) == b'0' => Some(|b| b.is_ascii_hexdigit()),
        b'o' | b'O' if c.peek(0) == b'0' => Some(|b| matches!(b, b'0'..=b'7')),
        b'b' | b'B' if c.peek(0) == b'0' => Some(|b| matches!(b, b'0' | b'1')),
        _ => None,
    };
    let end = digits.map_or_else(|| c.decimal_end(b'_'), |ok| c.i + 2 + c.digits(c.i + 2, b'_', ok));
    if matches!(c.at(end), b'j' | b'J') {
        c.put(end + 1, Others, PLAIN);
    } else {
        c.put(end, Number, PLAIN);
    }
    c.put(c.word_end(c.i), Error, PLAIN);
}

fn toml(stack: &mut Vec<Open>, c: &mut Cursor<'_>) {
    // A key comes first in a line, unless something is still open.
    let mut value = false;
    while !c.done() {
        let b = c.peek(0);
        if let Some(&Open::TomlText(quote)) = stack.last() {
            let run = (0..5).take_while(|n| c.peek(*n) == quote).count();
            if run >= 3 {
                c.put_len(run, String);
                stack.pop();
            } else if b == b'\\' && quote == b'"' {
                toml_escape(c);
            } else {
                c.put_len(1, if quote == b'"' { String } else { VerbatimString });
            }
            continue;
        }
        if matches!(b, b' ' | b'\t') {
            c.i += 1;
            continue;
        }
        if b == b'#' {
            c.comment(c.s.len(), Comment);
            continue;
        }
        let inside = stack.last().cloned();
        if value || inside == Some(Open::TomlArray) {
            match b {
                b'"' | b'\'' => {
                    if c.peek(1) == b && c.peek(2) == b {
                        c.put_len(3, String);
                        stack.push(Open::TomlText(b));
                    } else {
                        toml_string(c, String, if b == b'"' { String } else { VerbatimString });
                    }
                }
                b'[' => {
                    c.put_len(1, Operator);
                    stack.push(Open::TomlArray);
                    continue;
                }
                b'{' => {
                    c.put_len(1, Operator);
                    stack.push(Open::TomlTable);
                }
                b']' | b',' => {
                    c.put_len(1, Operator);
                    if b == b']' && inside == Some(Open::TomlArray) {
                        stack.pop();
                    }
                }
                _ => {
                    let end = c.s[c.i..].iter().position(|b| b" \t,]}#".contains(b)).map_or(c.s.len(), |n| c.i + n).max(c.i + 1);
                    // A date may have a time after a space.
                    let dated = end == c.i + 10 && c.at(c.i + 4) == b'-' && c.at(end + 1).is_ascii_digit() && c.at(end + 3) == b':';
                    let style = match &c.s[c.i..end] {
                        b"true" | b"false" => Constant,
                        [first, ..] if first.is_ascii_digit() || matches!(first, b'+' | b'-') => Number,
                        b"inf" | b"nan" => Number,
                        _ => Error,
                    };
                    let time = if dated { c.s[end + 1..].iter().position(|b| b" \t,]}#".contains(b)).map_or(c.s.len(), |n| end + 1 + n) } else { end };
                    c.put(time, style, PLAIN);
                }
            }
            value = false;
            continue;
        }
        match b {
            b'[' if inside.is_none() && c.first() => {
                let double = c.peek(1) == b'[';
                let mut quote = 0;
                let start = c.i + 1 + usize::from(double);
                let end = (start..c.s.len()).find(|&i| {
                    let b = c.at(i);
                    if quote != 0 {
                        quote = if b == quote { 0 } else { quote };
                    } else if matches!(b, b'"' | b'\'') {
                        quote = b;
                    }
                    quote == 0 && b == b']'
                });
                c.put(end.map_or(c.s.len(), |e| e + 1 + usize::from(double)), Keyword, PLAIN);
            }
            b'=' => {
                c.put_len(1, Operator);
                value = true;
            }
            b'"' | b'\'' => toml_string(c, DataType, DataType),
            b',' => c.put_len(1, Operator),
            b'}' => {
                c.put_len(1, Operator);
                if inside == Some(Open::TomlTable) {
                    stack.pop();
                }
            }
            _ if is_word(b) || matches!(b, b'.' | b'-') => {
                let end = c.s[c.i..].iter().position(|&b| !is_word(b) && !matches!(b, b'.' | b'-')).map_or(c.s.len(), |n| c.i + n);
                c.put(end, DataType, PLAIN);
            }
            _ => c.put_len(1, Error),
        }
    }
}

fn toml_escape(c: &mut Cursor<'_>) {
    match c.escape(b"btnfr\"\\") {
        0 if c.i + 1 == c.s.len() => c.put_len(1, SpecialChar),
        0 => c.put_len(2, Error),
        n => c.put_len(n, SpecialChar),
    }
}

fn toml_string(c: &mut Cursor<'_>, quotes: Style, text: Style) {
    let quote = c.peek(0);
    let end = if quote == b'"' { c.quoted_end(quote) } else { c.s[c.i + 1..].iter().position(|&b| b == quote).map_or(c.s.len(), |n| c.i + n + 2) };
    c.put_len(1, quotes);
    while c.i + 1 < end {
        if quote == b'"' && c.peek(0) == b'\\' { toml_escape(c) } else { c.put_len(1, text) }
    }
    c.put(end, quotes, PLAIN);
}

fn json(stack: &mut Vec<Open>, c: &mut Cursor<'_>) {
    while !c.done() {
        let b = c.peek(0);
        let (key, pair) = match stack.last() {
            Some(Open::Json(b'{', value)) => (!value, true),
            _ => (false, false),
        };
        let mark = if pair { Function } else { Others };
        match b {
            b'"' => {
                let end = c.quoted_end(b'"');
                let text = if key { DataType } else { String };
                while c.i < end {
                    if c.peek(0) != b'\\' {
                        c.put_len(1, text);
                        continue;
                    }
                    match c.escape(b"\"\\/bfnrt") {
                        0 => c.put_len(2, Error),
                        n => c.put_len(n, Char),
                    }
                }
            }
            b'{' | b'[' => {
                c.put(c.i + 1, if b == b'{' { Function } else { Others }, BOLD);
                stack.push(Open::Json(b, false));
            }
            b'}' | b']' if !stack.is_empty() => {
                c.put(c.i + 1, mark, BOLD);
                stack.pop();
            }
            b':' if key => {
                c.put(c.i + 1, Function, BOLD);
                if let Some(Open::Json(_, value)) = stack.last_mut() {
                    *value = true;
                }
            }
            b',' if !stack.is_empty() => {
                c.put(c.i + 1, mark, BOLD);
                if let Some(Open::Json(_, value)) = stack.last_mut() {
                    *value = false;
                }
            }
            b' ' | b'\t' => c.i += 1,
            b'-' | b'0'..=b'9' => {
                let from = c.i;
                c.i += usize::from(b == b'-');
                let end = c.decimal_end(0);
                c.i = from;
                c.put(end.max(from + 1), if end > from + usize::from(b == b'-') { Number } else { Error }, PLAIN);
            }
            _ => {
                let word = matches!(c.word(), b"true" | b"false" | b"null");
                let end = c.word_end(c.i).max(c.i + 1);
                c.put(end, if word { Keyword } else { Error }, PLAIN);
            }
        }
    }
}
