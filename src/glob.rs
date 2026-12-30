//! Python `fnmatch.fnmatchcase`-compatible shell-style glob matching.
//!
//! Supports `*` (matches any run of characters, including `/` and newlines), `?`
//! (any single character) and `[seq]` / `[!seq]` character classes. Matching is
//! full-string and case-sensitive, like `fnmatchcase`.

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Ch(char),
    Range(char, char),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Star,
    Any,
    Lit(char),
    Class { negate: bool, items: Vec<Item> },
    Never,
}

fn parse_class(content: &[char]) -> Vec<Item> {
    let mut items = Vec::new();
    let mut k = 0usize;
    while k < content.len() {
        if k + 2 < content.len() && content[k + 1] == '-' {
            items.push(Item::Range(content[k], content[k + 2]));
            k += 3;
        } else {
            items.push(Item::Ch(content[k]));
            k += 1;
        }
    }
    items
}

fn tokenize(pat: &str) -> Vec<Tok> {
    let chars: Vec<char> = pat.chars().collect();
    let n = chars.len();
    let mut tokens: Vec<Tok> = Vec::new();
    let mut i = 0usize;
    while i < n {
        let c = chars[i];
        i += 1;
        match c {
            '*' => {
                if tokens.last() != Some(&Tok::Star) {
                    tokens.push(Tok::Star);
                }
            }
            '?' => tokens.push(Tok::Any),
            '[' => {
                let mut j = i;
                if j < n && chars[j] == '!' {
                    j += 1;
                }
                if j < n && chars[j] == ']' {
                    j += 1;
                }
                while j < n && chars[j] != ']' {
                    j += 1;
                }
                if j >= n {
                    tokens.push(Tok::Lit('['));
                } else {
                    let stuff: Vec<char> = chars[i..j].to_vec();
                    i = j + 1;
                    if stuff.is_empty() {
                        tokens.push(Tok::Never);
                    } else if stuff == vec!['!'] {
                        tokens.push(Tok::Any);
                    } else {
                        let negate = stuff[0] == '!';
                        let body: &[char] = if negate { &stuff[1..] } else { &stuff[..] };
                        tokens.push(Tok::Class {
                            negate,
                            items: parse_class(body),
                        });
                    }
                }
            }
            other => tokens.push(Tok::Lit(other)),
        }
    }
    tokens
}

fn go(ti: usize, si: usize, tokens: &[Tok], text: &[char], memo: &mut [Vec<u8>]) -> bool {
    let cached = memo[ti][si];
    if cached != 0 {
        return cached == 2;
    }
    let res = if ti == tokens.len() {
        si == text.len()
    } else {
        match &tokens[ti] {
            Tok::Star => {
                let mut found = false;
                for k in si..=text.len() {
                    if go(ti + 1, k, tokens, text, memo) {
                        found = true;
                        break;
                    }
                }
                found
            }
            Tok::Any => si < text.len() && go(ti + 1, si + 1, tokens, text, memo),
            Tok::Lit(c) => {
                si < text.len() && text[si] == *c && go(ti + 1, si + 1, tokens, text, memo)
            }
            Tok::Class { negate, items } => {
                if si >= text.len() {
                    false
                } else {
                    let ch = text[si];
                    let mut hit = items.iter().any(|it| match it {
                        Item::Ch(c) => *c == ch,
                        Item::Range(a, b) => *a <= ch && ch <= *b,
                    });
                    if *negate {
                        hit = !hit;
                    }
                    hit && go(ti + 1, si + 1, tokens, text, memo)
                }
            }
            Tok::Never => false,
        }
    };
    memo[ti][si] = if res { 2 } else { 1 };
    res
}

/// Case-sensitive shell-style glob match (Python `fnmatch.fnmatchcase` semantics).
pub fn fnmatchcase(name: &str, pat: &str) -> bool {
    GlobPattern::new(pat).is_match(name)
}

/// A pre-compiled glob pattern (tokenised once, reused for every name).
#[derive(Debug, Clone)]
pub struct GlobPattern {
    literal: Option<String>,
    tokens: Vec<Tok>,
}

impl GlobPattern {
    pub fn new(pat: &str) -> GlobPattern {
        if !pat.contains(['*', '?', '[']) {
            return GlobPattern {
                literal: Some(pat.to_string()),
                tokens: Vec::new(),
            };
        }
        GlobPattern {
            literal: None,
            tokens: tokenize(pat),
        }
    }

    pub fn is_match(&self, name: &str) -> bool {
        if let Some(literal) = &self.literal {
            return literal == name;
        }
        let text: Vec<char> = name.chars().collect();
        let mut memo: Vec<Vec<u8>> = vec![vec![0u8; text.len() + 1]; self.tokens.len() + 1];
        go(0, 0, &self.tokens, &text, &mut memo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_and_question() {
        assert!(fnmatchcase("my_project.egg-info", "*.egg-info"));
        assert!(!fnmatchcase("my_project.egg", "*.egg-info"));
        assert!(fnmatchcase("a/b/c", "a/*"));
        assert!(fnmatchcase("a/b/c", "a/*/c"));
        assert!(fnmatchcase("abc", "a?c"));
        assert!(!fnmatchcase("ac", "a?c"));
        assert!(fnmatchcase("a\nc", "a?c")); // DOTALL: '?' matches newline
    }

    #[test]
    fn star_matches_empty_and_everything() {
        assert!(fnmatchcase("", "*"));
        assert!(fnmatchcase("anything at all", "*"));
        assert!(fnmatchcase("example.com", "example.com"));
        assert!(!fnmatchcase("example.com", "*.example.com"));
        assert!(fnmatchcase("api.example.com", "*.example.com"));
    }

    #[test]
    fn character_classes() {
        assert!(fnmatchcase("a", "[abc]"));
        assert!(!fnmatchcase("d", "[abc]"));
        assert!(fnmatchcase("d", "[!abc]"));
        assert!(!fnmatchcase("a", "[!abc]"));
        assert!(fnmatchcase("m", "[a-z]"));
        assert!(!fnmatchcase("M", "[a-z]")); // case-sensitive
        assert!(fnmatchcase("5", "[0-9]"));
        assert!(fnmatchcase("a", "[a-]"));
        assert!(fnmatchcase("-", "[a-]"));
    }

    #[test]
    fn edge_cases_match_python_fnmatch() {
        // Python: fnmatchcase('[', '[') is True (unterminated class is a literal '[')
        assert!(fnmatchcase("[", "["));
        assert!(fnmatchcase("[]", "[]"));
        assert!(!fnmatchcase("x", "[!]")); // '[!]' is an unterminated class -> literal "[!]"
        assert!(fnmatchcase("[!]", "[!]"));
        assert!(!fnmatchcase("", "[!]"));
        assert!(fnmatchcase("^", "[^a]")); // '^' is a literal in fnmatch
        assert!(fnmatchcase("a", "[^a]"));
        assert!(fnmatchcase("a", "[!]]"));
        assert!(!fnmatchcase("]", "[!]]"));
        assert!(fnmatchcase("]", "[]]"));
        assert!(fnmatchcase("x", "[!]a]"));
        assert!(fnmatchcase("-", "[-a]"));
        assert!(fnmatchcase("a", "[-a]"));
        assert!(fnmatchcase("-", "[a-]"));
        assert!(!fnmatchcase("b", "[a-]"));
    }

    #[test]
    fn consecutive_stars_collapse() {
        assert!(fnmatchcase("abcdef", "a***f"));
        assert!(fnmatchcase("af", "a**f"));
    }
}
