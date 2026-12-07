use std::collections::VecDeque;

const LIMIT: usize = 50;

#[derive(Default)]
pub struct History {
    entries: VecDeque<String>,
    browsing: Option<Browse>,
}

struct Browse {
    index: usize,
    original_draft: String,
}

impl History {
    pub fn record(&mut self, draft: String) {
        self.browsing = None;
        if self.entries.front() != Some(&draft) {
            self.entries.push_front(draft);
            self.entries.truncate(LIMIT);
        }
    }

    pub fn older(&mut self, draft: &str) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        if let Some(browse) = &mut self.browsing {
            let next = browse.index + 1;
            let entry = self.entries.get(next)?;
            browse.index = next;
            Some(entry.clone())
        } else {
            self.browsing = Some(Browse {
                index: 0,
                original_draft: draft.to_owned(),
            });
            self.entries.front().cloned()
        }
    }

    pub fn newer(&mut self) -> Option<String> {
        let browse = self.browsing.as_mut()?;
        if browse.index == 0 {
            return self.browsing.take().map(|browse| browse.original_draft);
        }
        browse.index -= 1;
        self.entries.get(browse.index).cloned()
    }
}
