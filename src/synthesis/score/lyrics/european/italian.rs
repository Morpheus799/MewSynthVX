use std::collections::HashMap;

pub(super) fn link(spellings: &[&str], words: &mut [Vec<Vec<String>>], classes: &HashMap<String, String>) {
    for i in 1..words.len() {
        if !triggers(spellings[i - 1]) || words[i - 1].is_empty() { continue; }
        let Some(syllable) = words[i].first_mut() else { continue; };
        let Some(first) = syllable.first().filter(|phone| {
            classes.get(*phone).is_some_and(|class| {
                matches!(class.as_str(), "stop" | "fricative" | "affricate" | "liquid" | "nasal")
            })
        }) else { continue; };
        if first == "s"
            && syllable.get(1).is_some_and(|phone| {
                classes.get(phone).is_none_or(|class| !matches!(class.as_str(), "vowel" | "diphthong"))
            })
        {
            continue;
        }
        syllable.insert(0, first.clone());
    }
}

fn triggers(word: &str) -> bool {
    let word = word.to_lowercase();
    word.ends_with(['à', 'è', 'é', 'ì', 'ò', 'ó', 'ù'])
        || matches!(
            word.as_str(),
            "a" | "blu" | "che" | "chi" | "da" | "do" | "e" | "fa" | "fra" | "fu"
                | "gru" | "ha" | "ho" | "ma" | "me" | "o" | "qua" | "qui" | "re" | "se"
                | "sta" | "sto" | "su" | "te" | "tra" | "tre" | "tu" | "va"
        )
}
