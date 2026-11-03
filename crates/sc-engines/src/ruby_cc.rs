// SPDX-License-Identifier: MIT
//! Ruby methods and their cyclomatic complexity, read line by line.
//!
//! A block opener (`def`, `class`, `module`, `begin`, `case`, `do`, and an
//! `if` / `unless` / `while` / `until` / `for` that starts a statement) is
//! pushed and an `end` pops it. A method spans its `def` to its matching
//! `end`. Comments, string contents, `=begin` blocks, and heredoc bodies are
//! skipped, so a keyword inside them is not counted.
//!
//! Each method starts at 1 and adds one per `if`, `elsif`, `unless`, `while`,
//! `until`, `for`, `when`, `rescue`, `and`, `or`, `&&`, `||`, and ternary
//! ` ? `. A modifier (`return 0 if x`) is a decision too.

use sc_core::Span;

use sc_graph::FunctionInfo;

enum Frame {
    /// A `def`: its display name, first line, and complexity so far.
    Def { name: String, start: u32, cc: u32 },
    /// A `class` or `module`. `singleton` is `class << self`.
    Namespace { name: String, singleton: bool },
    /// Any other block that an `end` closes.
    Block,
}

/// An open string, regex, or `%` literal.
struct Literal {
    /// The opening bracket when the delimiters nest (`%w[`), else `None`.
    open: Option<char>,
    close: char,
    /// Nested open brackets not yet closed.
    depth: u32,
    /// Whether `#{...}` interpolates, so a quote inside it does not close.
    interpolates: bool,
}

/// Parser state carried from one line to the next.
#[derive(Default)]
struct Carry {
    /// Inside a literal that did not close on its line.
    literal: Option<Literal>,
    /// Inside a `=begin` / `=end` block.
    doc: bool,
    /// Heredoc terminators still to be read, in order.
    heredocs: Vec<String>,
}

pub(crate) fn scan(rel: &str, text: &str) -> Vec<FunctionInfo> {
    let mut out = Vec::new();
    let mut stack: Vec<Frame> = Vec::new();
    let mut carry = Carry::default();
    for (index, raw) in text.lines().enumerate() {
        let line_no = index as u32 + 1;
        if let Some(term) = carry.heredocs.first() {
            if raw.trim() == term {
                carry.heredocs.remove(0);
            }
            continue;
        }
        if carry.doc {
            carry.doc = !raw.starts_with("=end");
            continue;
        }
        if raw.starts_with("=begin") {
            carry.doc = true;
            continue;
        }
        let code = code_part(raw, &mut carry);
        carry.heredocs.extend(heredoc_terms(&code));
        scan_line(rel, &code, line_no, &mut stack, &mut out);
    }
    out
}

/// The code on `line` with comments and the contents of strings, regexes,
/// and `%` literals removed. Each literal becomes `""`, so `x = "a" if y`
/// still reads as a modifier.
fn code_part(line: &str, carry: &mut Carry) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        if let Some(lit) = carry.literal.as_mut() {
            if c == '\\' {
                i += 1;
            } else if lit.interpolates && c == '#' && chars.get(i) == Some(&'{') {
                i = after_interpolation(&chars, i + 1);
            } else if Some(c) == lit.open {
                lit.depth += 1;
            } else if c == lit.close {
                if lit.depth == 0 {
                    carry.literal = None;
                    out.push('"');
                } else {
                    lit.depth -= 1;
                }
            }
            continue;
        }
        match c {
            '#' => break,
            // `<<~'EOS'` is a heredoc with a quoted terminator, not a string.
            '<' if chars.get(i) == Some(&'<') => {
                let (term, used) = quoted_heredoc(&chars[i + 1..]);
                out.push_str("<<");
                out.push_str(&term);
                i += 1 + used;
            }
            '"' | '`' | '\'' => {
                carry.literal = Some(Literal {
                    open: None,
                    close: c,
                    depth: 0,
                    interpolates: c != '\'',
                });
                out.push('"');
            }
            '/' if regex_starts(&out, chars.get(i).copied()) => {
                carry.literal = Some(Literal {
                    open: None,
                    close: '/',
                    depth: 0,
                    interpolates: true,
                });
                out.push('"');
            }
            // `?/` and `?"` are character literals. A `?` right after a name
            // ends a predicate (`empty?`), and a spaced one is a ternary.
            '?' if char_literal(&chars, i) => {
                i += if chars.get(i) == Some(&'\\') { 2 } else { 1 };
                out.push('"');
            }
            // `:/` and `:%` are operator symbols, not a regex or a literal.
            ':' if matches!(chars.get(i), Some('/' | '%')) && chars.get(i + 1) != Some(&'/') => {
                out.push_str(":_");
                i += 1;
            }
            // `` $` ``, `$"`, `$'`, and `$/` are global variables.
            '$' if chars.get(i).is_some_and(|next| next.is_ascii_punctuation()) => {
                out.push('$');
                out.push('_');
                i += 1;
            }
            '%' => match percent_literal(&chars[i..], &out) {
                Some((lit, used)) => {
                    carry.literal = Some(lit);
                    out.push('"');
                    i += used;
                }
                None => out.push(c),
            },
            _ => out.push(c),
        }
    }
    out
}

/// Whether the `?` just before `at` starts a character literal: it follows
/// something other than a name or a closing bracket, and a character follows
/// it that is not whitespace.
fn char_literal(chars: &[char], at: usize) -> bool {
    let prev = at.checked_sub(2).map(|p| chars[p]);
    let after_name =
        prev.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | ')' | ']' | '}' | '?' | '!'));
    !after_name && chars.get(at).is_some_and(|c| !c.is_whitespace())
}

/// The index just past the `}` that closes a `#{` whose body starts at `from`.
fn after_interpolation(chars: &[char], from: usize) -> usize {
    let mut depth = 1;
    let mut i = from;
    while i < chars.len() {
        match chars[i] {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

/// After `<<`: an optional `~` or `-`, then a quoted terminator. Returns the
/// heredoc marker without quotes (`~EOS`) and the characters used, or the
/// empty string and 0 when this `<<` is not a quoted heredoc.
fn quoted_heredoc(rest: &[char]) -> (String, usize) {
    let mut i = 0;
    let mut marker = String::new();
    if matches!(rest.first(), Some('~' | '-')) {
        marker.push(rest[0]);
        i += 1;
    }
    let Some(quote) = rest.get(i).copied().filter(|c| *c == '\'' || *c == '"') else {
        return (String::new(), 0);
    };
    let name: String = rest[i + 1..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == '_')
        .collect();
    if name.is_empty() || rest.get(i + 1 + name.len()) != Some(&quote) {
        return (String::new(), 0);
    }
    marker.push_str(&name);
    (marker, i + name.len() + 2)
}

/// Whether a `/` starts a regex rather than dividing: at the start of an
/// expression, after a keyword such as `if` or `when`, or as a spaced method
/// argument (`split /,/`).
fn regex_starts(before: &str, next: Option<char>) -> bool {
    let trimmed = before.trim_end();
    let Some(prev) = trimmed.chars().last() else {
        return true;
    };
    if "(,=!~|&{[;:?<>".contains(prev) {
        return true;
    }
    let word: String = trimmed
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if matches!(
        word.as_str(),
        "if" | "unless" | "when" | "elsif" | "and" | "or" | "not" | "return" | "while" | "until"
    ) {
        return true;
    }
    // `def /(other)` names the division operator.
    if word == "def" {
        return false;
    }
    let spaced = trimmed.len() < before.len();
    (prev.is_ascii_alphanumeric() || prev == '_')
        && spaced
        && next.is_some_and(|c| !c.is_whitespace() && c != '=')
}

/// A `%` literal starting just after the `%`: `%w[...]`, `%r{...}`, `%q(...)`,
/// or a bare `%(...)` where an expression starts. Returns the open literal and
/// the characters its opening used.
fn percent_literal(rest: &[char], before: &str) -> Option<(Literal, usize)> {
    let (kind, delim, used) = match rest.first() {
        Some(k) if "wWiIqQrsx".contains(*k) => (Some(*k), *rest.get(1)?, 2),
        Some(d) if "([{<".contains(*d) && regex_starts(before, None) => (None, *d, 1),
        _ => return None,
    };
    let (open, close) = match delim {
        '(' => (Some('('), ')'),
        '[' => (Some('['), ']'),
        '{' => (Some('{'), '}'),
        '<' => (Some('<'), '>'),
        other if !other.is_alphanumeric() && !other.is_whitespace() => (None, other),
        _ => return None,
    };
    let interpolates = kind.is_none_or(|k| "WIQrx".contains(k));
    Some((
        Literal {
            open,
            close,
            depth: 0,
            interpolates,
        },
        used,
    ))
}

/// Terminators of the heredocs that start on this line: `<<~EOS`, `<<-EOS`,
/// `<<EOS`, and their quoted forms. `class << self` and `a << b` have a space
/// after `<<` and are not heredocs.
fn heredoc_terms(code: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut rest = code;
    while let Some(at) = rest.find("<<") {
        let after = rest[at + 2..].trim_start_matches(['~', '-']);
        let after = after.trim_start_matches(['"', '\'']);
        let term: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if term
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
        {
            terms.push(term);
        }
        rest = &rest[at + 2..];
    }
    terms
}

struct Word<'a> {
    text: &'a str,
    /// Byte offset just past the word.
    end: usize,
    /// The last non-space character before the word, if any.
    before: Option<char>,
    /// The character right after the word, if any.
    after: Option<char>,
}

fn words(code: &str) -> Vec<Word<'_>> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut last_sig: Option<char> = None;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'?' || bytes[i] == b'!') {
                // `empty?` and `save!` are one name. `a ?b : c` is rare enough to ignore.
                if bytes.get(i + 1).is_none_or(|next| *next != b'=') {
                    i += 1;
                }
            }
            out.push(Word {
                text: &code[start..i],
                end: i,
                before: last_sig,
                after: code[i..].chars().next(),
            });
            last_sig = code[..i].chars().last();
            continue;
        }
        if c.is_ascii_digit() {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            last_sig = Some('0');
            continue;
        }
        if !c.is_whitespace() {
            last_sig = Some(c);
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// A keyword, not a method call (`x.class`, `range.end`), a symbol (`:if`),
/// a variable (`@end`, `$if`), or a hash key (`end: 3`).
fn is_keyword(word: &Word<'_>) -> bool {
    !matches!(word.before, Some('.' | ':' | '@' | '$')) && word.after != Some(':')
}

/// Whether a word starts a statement, so `if` / `unless` / `while` / `until`
/// opens a block instead of modifying the code before it. `return if x` and
/// `save! if x` are modifiers.
fn starts_statement(word: &Word<'_>, previous: Option<&str>) -> bool {
    match word.before {
        None => true,
        Some('=' | '(' | '[' | '{' | ',' | ';' | '|' | '&') => true,
        _ => matches!(previous, Some("then" | "else" | "do" | "begin")),
    }
}

fn scan_line(
    rel: &str,
    code: &str,
    line_no: u32,
    stack: &mut Vec<Frame>,
    out: &mut Vec<FunctionInfo>,
) {
    let words = words(code);
    let mut decisions = count_operators(code);
    // `while x do` opens one block, not two.
    let mut loop_opened = false;
    let mut previous: Option<&str> = None;
    let mut skip_until = 0;
    for word in &words {
        if word.end <= skip_until {
            continue;
        }
        if !is_keyword(word) {
            previous = Some(word.text);
            continue;
        }
        match word.text {
            "def" => {
                let (name, endless, consumed) = def_name(&code[word.end..]);
                skip_until = word.end + consumed;
                if !endless {
                    stack.push(Frame::Def {
                        name: qualified(stack, &name),
                        start: line_no,
                        cc: 1,
                    });
                } else {
                    out.push(info(rel, qualified(stack, &name), line_no, line_no, 1));
                }
            }
            "class" | "module" => {
                let rest = code[word.end..].trim_start();
                let singleton = rest.starts_with("<<");
                let name: String = if singleton {
                    String::new()
                } else {
                    rest.chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == ':')
                        .collect()
                };
                stack.push(Frame::Namespace { name, singleton });
            }
            "begin" | "case" => stack.push(Frame::Block),
            "do" => {
                if !loop_opened {
                    stack.push(Frame::Block);
                }
            }
            "if" | "unless" | "while" | "until" | "for" => {
                decisions += 1;
                if starts_statement(word, previous) {
                    stack.push(Frame::Block);
                    loop_opened = matches!(word.text, "while" | "until" | "for");
                }
            }
            "elsif" | "when" | "rescue" | "and" | "or" => decisions += 1,
            "end" => {
                if let Some(Frame::Def { name, start, cc }) = stack.pop() {
                    out.push(info(rel, name, start, line_no, cc + decisions));
                    decisions = 0;
                }
            }
            _ => {}
        }
        previous = Some(word.text);
    }
    if decisions > 0 {
        if let Some(Frame::Def { cc, .. }) = stack
            .iter_mut()
            .rev()
            .find(|frame| matches!(frame, Frame::Def { .. }))
        {
            *cc += decisions;
        }
    }
}

/// `&&`, `||`, and a ternary ` ? ` on the line.
fn count_operators(code: &str) -> u32 {
    (code.matches("&&").count() + code.matches("||").count() + code.matches(" ? ").count()) as u32
}

/// The method name after `def`, whether it is an endless method
/// (`def name(x) = x + 1`), and how many bytes of `rest` the header used.
fn def_name(rest: &str) -> (String, bool, usize) {
    let trimmed = rest.trim_start();
    let lead = rest.len() - trimmed.len();
    let name_len = trimmed
        .find(|c: char| c.is_whitespace() || c == '(' || c == ';')
        .unwrap_or(trimmed.len());
    let name = &trimmed[..name_len];
    let mut after = &trimmed[name_len..];
    let mut used = lead + name_len;
    if after.starts_with('(') {
        let mut depth = 0;
        for (i, c) in after.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        used += i + 1;
                        after = &after[i + 1..];
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    let tail = after.trim_start();
    let endless = tail.starts_with('=') && !tail.starts_with("==") && !tail.starts_with("=~");
    (name.to_string(), endless, used)
}

/// `Outer::Inner#name` for an instance method, `Outer.name` for `def self.name`
/// or a method inside `class << self`, and the bare name at the top level.
fn qualified(stack: &[Frame], name: &str) -> String {
    let mut path = Vec::new();
    let mut singleton = false;
    for frame in stack {
        if let Frame::Namespace {
            name,
            singleton: is_singleton,
        } = frame
        {
            if *is_singleton {
                singleton = true;
            } else if !name.is_empty() {
                path.push(name.as_str());
            }
        }
    }
    let (name, singleton) = match name.strip_prefix("self.") {
        Some(rest) => (rest, true),
        None => (name, singleton),
    };
    if path.is_empty() {
        return name.to_string();
    }
    let owner = path.join("::");
    if singleton {
        format!("{owner}.{name}")
    } else {
        format!("{owner}#{name}")
    }
}

fn info(rel: &str, symbol: String, start: u32, end: u32, cc: u32) -> FunctionInfo {
    FunctionInfo {
        file: rel.to_string(),
        symbol,
        span: Span {
            start_line: start,
            start_col: 1,
            end_line: end.max(start),
            end_col: 1,
        },
        cc: cc.max(1),
    }
}

#[cfg(test)]
mod tests {
    use super::scan;

    fn found(text: &str) -> Vec<(String, u32, u32, u32)> {
        scan("lib/a.rb", text)
            .into_iter()
            .map(|f| (f.symbol, f.span.start_line, f.span.end_line, f.cc))
            .collect()
    }

    #[test]
    fn counts_branches_and_spans_to_the_matching_end() {
        let text = "\
class Calc
  def classify(n)
    if n < 0
      :negative
    elsif n == 0
      :zero
    else
      n.even? && n > 10 ? :big_even : :other
    end
  end

  def self.build
    new
  end
end
";
        assert_eq!(
            found(text),
            vec![
                // 1 + if + elsif + && + ternary
                ("Calc#classify".into(), 2, 10, 5),
                ("Calc.build".into(), 12, 14, 1),
            ]
        );
    }

    #[test]
    fn a_modifier_is_a_decision_but_does_not_open_a_block() {
        let text = "\
def guard(x)
  return 0 if x.nil?
  return 1 unless x.positive?
  x += 1 while x < 3
  begin
    risky
  rescue ArgumentError
    0
  end
end
";
        // 1 + if + unless + while + rescue
        assert_eq!(found(text), vec![("guard".into(), 1, 10, 5)]);
    }

    #[test]
    fn bare_return_bang_and_predicate_modifiers_do_not_open_blocks() {
        let text = "\
def save(record)
  return if record.nil?
  record.save! if record.valid?
  flags = %w[begin end]
  record
end

def after
  1
end
";
        // 1 + if + if; `%w[begin end]` holds no keywords.
        assert_eq!(
            found(text),
            vec![("save".into(), 1, 6, 3), ("after".into(), 8, 10, 1)]
        );
    }

    #[test]
    fn loops_with_do_and_blocks_close_once() {
        let text = "\
module Outer
  module Inner
    def walk(items)
      items.each do |item|
        puts item
      end
      while items.any? do
        items.pop
      end
      for i in 1..3 do
        p i
      end
      items.map { |x| x * 2 }
    end
  end
end
";
        // 1 + while + for
        assert_eq!(found(text), vec![("Outer::Inner#walk".into(), 3, 14, 3)]);
    }

    #[test]
    fn keywords_in_strings_comments_heredocs_and_names_are_ignored() {
        let text = "\
def quiet
  # if this were code it would count
  msg = \"if and or while\"
  other = 'unless'
  doc = <<~TEXT
    if inside a heredoc
    end
  TEXT
  range.end
  { if: 1, end: 2 }
  :if
end
=begin
def hidden
end
=end
";
        assert_eq!(found(text), vec![("quiet".into(), 1, 12, 1)]);
    }

    #[test]
    fn regexes_interpolation_and_percent_literals_hide_their_contents() {
        let text = "\
def literals(path, d)
  if /#{SEP}'/o.match?(path)
    path.split /\"#/
  end
  x = \"#{h[\"end\"]} done\"
  y = %Q[  \"#{o}[#{d.gsub(/[\\\"\\[\\]]/, 'q')}]\" ]
  z = %w[
    begin end
  ]
  w = <<~'EOS'
    def not_code
  EOS
  half = total / 2 if ok
  dir.chomp(?/) + $` + $'
  memberwise(:/, x)
end
";
        // 1 + if + if; nothing inside a literal opens or closes a block.
        assert_eq!(found(text), vec![("literals".into(), 1, 16, 3)]);
    }

    #[test]
    fn operator_methods_are_not_regexes() {
        let text = "\
class Vec2
  def /(x); memberwise(:/, x) end
  def %(x)
    x
  end
end
";
        assert_eq!(
            found(text),
            vec![("Vec2#/".into(), 2, 2, 1), ("Vec2#%".into(), 3, 5, 1)]
        );
    }

    #[test]
    fn statement_if_opens_a_block_after_an_assignment() {
        let text = "\
def pick(a)
  value = if a
            1
          else
            2
          end
  value
end
";
        assert_eq!(found(text), vec![("pick".into(), 1, 8, 2)]);
    }

    #[test]
    fn endless_one_line_and_singleton_methods() {
        let text = "\
class Box
  def size = 3
  def ==(other) = other.is_a?(Box)
  def one; 1; end
  class << self
    def make(x)
      x || 0
    end
  end
  private def hidden?
    false
  end
end
";
        assert_eq!(
            found(text),
            vec![
                ("Box#size".into(), 2, 2, 1),
                ("Box#==".into(), 3, 3, 1),
                ("Box#one".into(), 4, 4, 1),
                ("Box.make".into(), 6, 8, 2),
                ("Box#hidden?".into(), 10, 12, 1),
            ]
        );
    }

    #[test]
    fn case_when_counts_each_branch() {
        let text = "\
def kind(x)
  case x
  when Integer then :int
  when String, Symbol then :text
  else :other
  end
end
";
        assert_eq!(found(text), vec![("kind".into(), 1, 7, 3)]);
    }
}
