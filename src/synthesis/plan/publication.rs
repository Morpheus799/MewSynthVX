use super::{GlobalBlick, OwnerInput};

impl OwnerInput {
    pub fn publication_bounds(&self) -> (GlobalBlick, Option<GlobalBlick>) {
        let mut first = None::<i64>;
        let mut last = None::<i64>;
        for note in &self.notes {
            if note.attributes.get("muted").and_then(serde_json::Value::as_bool)==Some(true) {continue;}
            let Some(start) = note.onset.0.checked_add(self.content_offset.0) else {continue};
            let Some(end) = start.checked_add(note.duration) else {continue};
            first = Some(first.map_or(start, |v| v.min(start)));
            last = Some(last.map_or(end, |v| v.max(end)));
        }
        let mut begin = if first.is_some_and(|first| self.visible_begin.0 <= first) {GlobalBlick(0)} else {self.visible_begin};
        let mut end = self.visible_end.filter(|end| last.is_none_or(|last| end.0 < last));
        if let Some((section_begin,section_end)) = self.section_bounds {
            begin = GlobalBlick(begin.0.max(section_begin.0));
            if let Some(limit) = section_end {end = Some(GlobalBlick(end.map_or(limit.0, |end| end.0.min(limit.0))));}
        }
        (begin, end)
    }

    pub fn publication_range(&self) -> std::ops::Range<i64> {
        let (begin,end) = self.publication_bounds();
        begin.0..end.map_or(i64::MAX, |end| end.0)
    }
}
