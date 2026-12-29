//! Phoneme data shipped with RynthVX so voicebanks can resolve their phoneme
//! tables without an installed Synthesizer V Studio. Files are written once
//! into `Library/Phonemes` and then read in place like any user-selected data.

use std::path::Path;

const FILES: &[(&str, &[u8])] = &[
    ("clf-data/cantonese-xsampa-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/cantonese-xsampa-dict.txt")),
    ("clf-data/cantonese-xsampa-jsm.txt", include_bytes!("../../../assets/phoneme-data/clf-data/cantonese-xsampa-jsm.txt")),
    ("clf-data/cantonese-xsampa-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data/cantonese-xsampa-phones.txt")),
    ("clf-data/cedict-canto.txt", include_bytes!("../../../assets/phoneme-data/clf-data/cedict-canto.txt")),
    ("clf-data/cedict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/cedict.txt")),
    ("clf-data/cmudict-07b.txt", include_bytes!("../../../assets/phoneme-data/clf-data/cmudict-07b.txt")),
    ("clf-data/edict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/edict.txt")),
    ("clf-data/english-arpabet-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data/english-arpabet-jsm.data")),
    ("clf-data/english-arpabet-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data/english-arpabet-phones.txt")),
    ("clf-data/japanese-hira2romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-hira2romaji-dict.txt")),
    ("clf-data/japanese-kanji-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-kanji-jsm.data")),
    ("clf-data/japanese-kata2romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-kata2romaji-dict.txt")),
    ("clf-data/japanese-romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-romaji-dict.txt")),
    ("clf-data/japanese-romaji-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-romaji-jsm.data")),
    ("clf-data/japanese-romaji-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-romaji-phones.txt")),
    ("clf-data/japanese-sute2romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-sute2romaji-dict.txt")),
    ("clf-data/japanese-tokenizer.data", include_bytes!("../../../assets/phoneme-data/clf-data/japanese-tokenizer.data")),
    ("clf-data/mandarin-xsampa-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data/mandarin-xsampa-dict.txt")),
    ("clf-data/mandarin-xsampa-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data/mandarin-xsampa-jsm.data")),
    ("clf-data/mandarin-xsampa-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data/mandarin-xsampa-phones.txt")),
    ("clf-data2/cantonese-xsampa-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/cantonese-xsampa-dict.txt")),
    ("clf-data2/cantonese-xsampa-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data2/cantonese-xsampa-jsm.data")),
    ("clf-data2/cantonese-xsampa-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/cantonese-xsampa-phones.txt")),
    ("clf-data2/cedict-canto.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/cedict-canto.txt")),
    ("clf-data2/cedict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/cedict.txt")),
    ("clf-data2/cmudict-07b.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/cmudict-07b.txt")),
    ("clf-data2/edict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/edict.txt")),
    ("clf-data2/english-arpabet-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data2/english-arpabet-jsm.data")),
    ("clf-data2/english-arpabet-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/english-arpabet-phones.txt")),
    ("clf-data2/english-arpabet-reverse-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data2/english-arpabet-reverse-jsm.data")),
    ("clf-data2/japanese-hira2romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-hira2romaji-dict.txt")),
    ("clf-data2/japanese-kanji-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-kanji-jsm.data")),
    ("clf-data2/japanese-kata2romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-kata2romaji-dict.txt")),
    ("clf-data2/japanese-romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-romaji-dict.txt")),
    ("clf-data2/japanese-romaji-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-romaji-jsm.data")),
    ("clf-data2/japanese-romaji-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-romaji-phones.txt")),
    ("clf-data2/japanese-sute2romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-sute2romaji-dict.txt")),
    ("clf-data2/japanese-tokenizer.data", include_bytes!("../../../assets/phoneme-data/clf-data2/japanese-tokenizer.data")),
    ("clf-data2/korean-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/korean-dict.txt")),
    ("clf-data2/korean-jamo2romaji-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/korean-jamo2romaji-dict.txt")),
    ("clf-data2/korean-xsampa-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/korean-xsampa-dict.txt")),
    ("clf-data2/korean-xsampa-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data2/korean-xsampa-jsm.data")),
    ("clf-data2/korean-xsampa-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/korean-xsampa-phones.txt")),
    ("clf-data2/mandarin-xsampa-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/mandarin-xsampa-dict.txt")),
    ("clf-data2/mandarin-xsampa-jsm.data", include_bytes!("../../../assets/phoneme-data/clf-data2/mandarin-xsampa-jsm.data")),
    ("clf-data2/mandarin-xsampa-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/mandarin-xsampa-phones.txt")),
    ("clf-data2/spanish-xsampa-dict.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/spanish-xsampa-dict.txt")),
    ("clf-data2/spanish-xsampa-phones.txt", include_bytes!("../../../assets/phoneme-data/clf-data2/spanish-xsampa-phones.txt")),
];

/// Copies any missing bundled phoneme files into `Library/Phonemes`.
pub fn prepare_bundled_phonemes() {
    use std::sync::OnceLock;
    static DONE: OnceLock<()> = OnceLock::new();
    if DONE.get().is_some() { return; }
    let _ = write_missing();
    let _ = DONE.set(());
}

fn write_missing() -> Result<(), String> {
    let root = super::phonemes_folder()?;
    for (relative, bytes) in FILES {
        let path = root.join(relative);
        if path.is_file() { continue; }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
    }
    Ok(())
}
