use std::collections::HashMap;

/// Repeated i and u keep their own syllable. A different preceding
/// vowel can instead absorb the standalone nucleus as a coda.
pub(super) fn attach_codas(
    syllables: Vec<Vec<String>>,
    codas: &HashMap<String, String>,
) -> Vec<Vec<String>> {
    let mut output: Vec<Vec<String>> = Vec::with_capacity(syllables.len());
    for syllable in syllables {
        if let [nucleus] = syllable.as_slice()
            && let Some(coda) = codas.get(nucleus)
            && let Some(previous) = output.last_mut()
            && !(matches!(nucleus.as_str(), "i" | "u") && previous.last() == Some(nucleus))
            && previous
                .last()
                .is_some_and(|phone| matches!(phone.as_str(), "a" | "i" | "u" | "e" | "o" | "N"))
        {
            previous.push(coda.clone());
            continue;
        }
        output.push(syllable);
    }
    output
}
