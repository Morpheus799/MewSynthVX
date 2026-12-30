use serde_json::{Value, json};
use std::path::Path;

pub(super) fn run(
    input: &Path,
    output: &Path,
    members: usize,
    unload: bool,
) -> Result<Value, Box<dyn std::error::Error>> {
    if output.exists() {
        return Err("Output already exists".into());
    }
    let project = mewsynthvx::storage::load(input)?;
    let mut editor = crate::editor::Editor::new(project);
    editor.track_focus = true;
    let created = editor.split_unison_tracks(members, unload)?;
    mewsynthvx::storage::save(output, &editor.project)?;
    Ok(json!({"created":created,"output":output}))
}
