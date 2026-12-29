//! Private, reproducible fallback tables. User libraries are never written here.
use std::{fs, path::PathBuf, sync::Mutex};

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

/// Publish only complete files. An interrupted install can resume on the next request.
pub fn prepare_bundled_phonemes() -> Result<PathBuf, String> {
    static READY: Mutex<Option<PathBuf>> = Mutex::new(None);
    let mut ready = READY.lock().map_err(|_| "Phoneme installation lock failed")?;
    let root = crate::platform::settings_directory()?.join("Library/Phonemes/bundled-v1");
    if ready.as_ref() == Some(&root) && root.is_dir() {
        return Ok(root);
    }

    for &(relative, bytes) in FILES {
        let path = root.join(relative);
        match fs::read(&path) {
            Ok(current) if current == bytes => continue,
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("Cannot read {}: {error}", path.display())),
        }
        let parent = path.parent().ok_or("Invalid bundled phoneme path")?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Cannot create {}: {error}", parent.display()))?;
        crate::storage::atomic_write(&path, bytes)?;
    }
    *ready = Some(root.clone());
    Ok(root)
}
