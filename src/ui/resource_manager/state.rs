use std::collections::BTreeMap;
use crate::synthesis::voice::{VoiceProductKey, VoiceRevision};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ResourceScope { #[default] All, Voices, Instruments, Problems }

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ResourceKey {
    Voice(String, VoiceRevision),
    Instrument(String, VoiceRevision),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ResourceManagerState {
    pub open: bool,
    pub scope: ResourceScope,
    pub query: String,
    pub loadable_only: bool,
    pub sort: super::Sort,
    pub selected_voice_versions: BTreeMap<VoiceProductKey, crate::synthesis::settings::VoiceSelection>,
    pub selected_instrument_versions: BTreeMap<String, VoiceRevision>,
    pub expanded: Option<ResourceKey>,
    pub generation: u64,
}

impl ResourceManagerState {
    pub(crate) fn open(&mut self, scope: ResourceScope) { self.scope = scope; self.open = true; }
    pub(crate) fn close(&mut self) { self.open = false; self.expanded = None; }
}
