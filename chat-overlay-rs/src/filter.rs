use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
};

const IGNORED: &[u8] = b"`~!@#$%^&*()-_=+\\|[{]};:'\",<.>/? ";
const STAR: u16 = b'*' as u16;

pub type Replacements = BTreeMap<String, String>;

fn normalized(c: u16) -> Option<u16> {
    if c < 128 && IGNORED.contains(&(c as u8)) {
        None
    } else if (u16::from(b'A')..=u16::from(b'Z')).contains(&c) {
        Some(c + 32)
    } else {
        Some(c)
    }
}

#[derive(Default)]
struct Node {
    children: HashMap<u16, usize>,
    word: Option<usize>,
}

pub struct Word {
    pub text: String,
    pub key: String,
    pub default: String,
}

pub struct Filter {
    trie: Vec<Node>,
    pub catalogue: Vec<Word>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PreviewMark {
    Sensitive,
    CustomReplacement,
}

pub struct Preview {
    pub text: String,
    pub send_text: String,
    pub highlights: Vec<(Range<usize>, PreviewMark)>,
}

impl Preview {
    fn from_units(
        output: &[u16],
        mut display: Vec<u16>,
        masked: &[bool],
        custom: &[Range<usize>],
    ) -> Self {
        let mut styles: Vec<_> = masked
            .iter()
            .map(|&marked| marked.then_some(PreviewMark::Sensitive))
            .collect();
        // Default masking is visible only in the outgoing text. In the UI
        // preserve the source unless a custom rule actually replaced it.
        for range in custom {
            display[range.clone()].copy_from_slice(&output[range.clone()]);
            styles[range.clone()].fill(Some(PreviewMark::CustomReplacement));
        }
        let mut text = String::new();
        let mut highlights: Vec<(Range<usize>, PreviewMark)> = Vec::new();
        let mut offset = 0;
        for ch in char::decode_utf16(display) {
            let ch = ch.unwrap_or(char::REPLACEMENT_CHARACTER);
            let next = offset + ch.len_utf16();
            let start = text.len();
            text.push(ch);
            if let Some(style) = styles[offset..next].iter().flatten().next().copied() {
                if let Some((last, last_style)) = highlights.last_mut()
                    && last.end == start
                    && *last_style == style
                {
                    last.end = text.len();
                } else {
                    highlights.push((start..text.len(), style));
                }
            }
            offset = next;
        }
        Self {
            text,
            send_text: String::from_utf16_lossy(output),
            highlights,
        }
    }
}

pub enum ReplacementProblem {
    Empty,
    Multiline,
    ControlCharacter,
    SlashCommand,
    TooLong(usize),
    Matches {
        words: Vec<usize>,
        skipped_separators: bool,
    },
}

impl Filter {
    pub fn load() -> Result<Self> {
        let json = include_str!("../assets/words-zh-cn-reduced.json");
        let words: Vec<String> = serde_json::from_str(json).context("内置词表格式错误")?;
        ensure!(!words.is_empty(), "内置词表为空");
        let mut filter = Self {
            trie: vec![Node::default()],
            catalogue: Vec::new(),
        };
        for word in words {
            let keys: Vec<_> = word.encode_utf16().filter_map(normalized).collect();
            if keys.is_empty() {
                continue;
            }
            let mut node = 0;
            for &key in &keys {
                let next = match filter.trie[node].children.get(&key) {
                    Some(&next) => next,
                    None => {
                        let next = filter.trie.len();
                        filter.trie.push(Node::default());
                        filter.trie[node].children.insert(key, next);
                        next
                    }
                };
                node = next;
            }
            let key = String::from_utf16_lossy(&keys);
            filter.trie[node].word = Some(filter.catalogue.len());
            let default = String::from_utf16_lossy(
                &word
                    .encode_utf16()
                    .map(|c| if normalized(c).is_some() { STAR } else { c })
                    .collect::<Vec<_>>(),
            );
            filter.catalogue.push(Word {
                text: word,
                key,
                default,
            });
        }
        Ok(filter)
    }

    pub fn matching_words(&self, sentence: &str) -> Vec<usize> {
        self.matches(sentence).0
    }

    fn matches(&self, sentence: &str) -> (Vec<usize>, bool) {
        let units: Vec<_> = sentence.encode_utf16().collect();
        let offsets: Vec<_> = normalized_offsets(&units).collect();
        let mut seen = HashSet::new();
        let mut words = Vec::new();
        let mut skipped_separators = false;
        for start in 0..offsets.len() {
            if let Some((end, word)) = self.longest(&offsets, start) {
                skipped_separators |= offsets[end].0 - offsets[start].0 > end - start;
                if seen.insert(word) {
                    words.push(word);
                }
            }
        }
        (words, skipped_separators)
    }

    fn longest(&self, offsets: &[(usize, u16)], start: usize) -> Option<(usize, usize)> {
        let mut node = 0;
        let mut last = None;
        for (i, &(_, key)) in offsets.iter().enumerate().skip(start) {
            let Some(&next) = self.trie[node].children.get(&key) else {
                break;
            };
            node = next;
            if let Some(word) = self.trie[node].word {
                last = Some((i, word));
            }
        }
        last
    }

    // Keep V1's overlapping and multi-pass star masking intact.
    fn mask(&self, output: &mut [u16], marked: &mut [bool]) -> bool {
        let mut any = false;
        let mut offsets = Vec::with_capacity(output.len());
        loop {
            offsets.clear();
            offsets.extend(normalized_offsets(output));
            let mut changed = false;
            for start in 0..offsets.len() {
                if let Some((end, _)) = self.longest(&offsets, start) {
                    for &(offset, _) in &offsets[start..=end] {
                        output[offset] = STAR;
                        marked[offset] = true;
                    }
                    changed = true;
                }
            }
            if !changed {
                return any;
            }
            // '*' is ignored by V1, so one pass can expose another match.
            any = true;
        }
    }

    pub fn preview(&self, draft: &str, replacements: &Replacements, limit: usize) -> Preview {
        let original: Vec<_> = draft.encode_utf16().collect();
        let mut fallback = original.clone();
        let mut marked = vec![false; original.len()];
        if !self.mask(&mut fallback, &mut marked) {
            return Preview {
                text: draft.into(),
                send_text: draft.into(),
                highlights: Vec::new(),
            };
        }
        self.customized(&original, &fallback, &marked, replacements, limit)
            .unwrap_or_else(|| Preview::from_units(&fallback, original, &marked, &[]))
    }

    pub fn replacement_allowed(&self, value: &str) -> bool {
        self.replacement_problem(value).is_none()
    }

    pub fn replacement_problem(&self, value: &str) -> Option<ReplacementProblem> {
        use ReplacementProblem::*;
        if value.contains(['\r', '\n']) {
            return Some(Multiline);
        }
        if value.chars().any(char::is_control) {
            return Some(ControlCharacter);
        }
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Some(Empty);
        }
        if trimmed.starts_with('/') {
            return Some(SlashCommand);
        }
        let length = trimmed.encode_utf16().count();
        if length > 64 {
            return Some(TooLong(length));
        }
        let (words, skipped_separators) = self.matches(trimmed);
        (!words.is_empty()).then_some(Matches {
            words,
            skipped_separators,
        })
    }

    fn customized(
        &self,
        original: &[u16],
        fallback: &[u16],
        fallback_marks: &[bool],
        replacements: &Replacements,
        limit: usize,
    ) -> Option<Preview> {
        if replacements.is_empty() {
            return None;
        }
        let offsets: Vec<_> = normalized_offsets(original).collect();
        let mut output = Vec::with_capacity(fallback.len());
        let mut display = Vec::with_capacity(fallback.len());
        let mut marked = Vec::with_capacity(fallback.len());
        let mut custom = Vec::new();
        let (mut index, mut copied) = (0, 0);
        while index < offsets.len() {
            let Some((end, word)) = self.longest(&offsets, index) else {
                index += 1;
                continue;
            };
            if let Some(replacement) = replacements.get(&self.catalogue[word].key) {
                let start = offsets[index].0;
                output.extend_from_slice(&fallback[copied..start]);
                display.extend_from_slice(&original[copied..start]);
                marked.extend_from_slice(&fallback_marks[copied..start]);
                let replacement_start = output.len();
                output.extend(replacement.encode_utf16());
                custom.push(replacement_start..output.len());
                display.resize(output.len(), 0);
                marked.resize(output.len(), false);
                copied = offsets[end].0 + 1;
            }
            index = end + 1;
        }
        if copied == 0 {
            return None;
        }
        output.extend_from_slice(&fallback[copied..]);
        display.extend_from_slice(&original[copied..]);
        marked.extend_from_slice(&fallback_marks[copied..]);
        if output.len() > limit {
            return None;
        }
        // New matches across a replacement boundary still use stars when sent.
        self.mask(&mut output, &mut marked);
        Some(Preview::from_units(&output, display, &marked, &custom))
    }
}

fn normalized_offsets(value: &[u16]) -> impl Iterator<Item = (usize, u16)> {
    value
        .iter()
        .enumerate()
        .filter_map(|(i, &c)| normalized(c).map(|key| (i, key)))
}
