use crate::{
    app::App,
    i18n::t,
    synthesis::{
        instruments::{Entry as InstrumentEntry, UnavailableRevision as UnavailableInstrument},
        voice::{VoiceCatalogEntry, VoiceRevision},
    },
};

#[derive(Clone, Copy)]
pub(crate) enum ResourceItem<'a> {
    Voice(&'a VoiceCatalogEntry),
    Instrument(&'a InstrumentEntry),
    UnavailableInstrument(&'a UnavailableInstrument),
}

pub(crate) trait ResourceDescriptor {
    fn resource_name(&self) -> String;
    fn resource_vendor(&self) -> String;
    fn resource_revision(&self) -> VoiceRevision;
    fn resource_path(&self) -> Option<&std::path::Path>;
    fn resource_loadable(&self) -> bool;
}

impl<T: ResourceDescriptor + ?Sized> ResourceDescriptor for &T {
    fn resource_name(&self) -> String { (*self).resource_name() }
    fn resource_vendor(&self) -> String { (*self).resource_vendor() }
    fn resource_revision(&self) -> VoiceRevision { (*self).resource_revision() }
    fn resource_path(&self) -> Option<&std::path::Path> { (*self).resource_path() }
    fn resource_loadable(&self) -> bool { (*self).resource_loadable() }
}

impl ResourceDescriptor for VoiceCatalogEntry {
    fn resource_name(&self) -> String { self.localized_display_name().to_owned() }
    fn resource_vendor(&self) -> String { self.localized_vendor().to_owned() }
    fn resource_revision(&self) -> VoiceRevision { self.revision }
    fn resource_path(&self) -> Option<&std::path::Path> { Some(self.directory.as_path()) }
    fn resource_loadable(&self) -> bool { self.availability.is_loadable() }
}

impl ResourceDescriptor for InstrumentEntry {
    fn resource_name(&self) -> String { self.name.clone() }
    fn resource_vendor(&self) -> String { self.vendor.clone() }
    fn resource_revision(&self) -> VoiceRevision { self.selection.revision }
    fn resource_path(&self) -> Option<&std::path::Path> { Some(self.main.as_path()) }
    fn resource_loadable(&self) -> bool { self.auxiliary.is_some() }
}

impl ResourceDescriptor for UnavailableInstrument {
    fn resource_name(&self) -> String {
        format!("{} {}", t("Unavailable instrument"), self.selection.database_id)
    }
    fn resource_vendor(&self) -> String { String::new() }
    fn resource_revision(&self) -> VoiceRevision { self.selection.revision }
    fn resource_path(&self) -> Option<&std::path::Path> { None }
    fn resource_loadable(&self) -> bool { false }
}

impl<'a> ResourceItem<'a> {
    pub(crate) fn descriptor(self) -> Box<dyn ResourceDescriptor + 'a> {
        match self {
            Self::Voice(entry) => Box::new(entry),
            Self::Instrument(entry) => Box::new(entry),
            Self::UnavailableInstrument(entry) => Box::new(entry),
        }
    }

    pub(crate) fn is_problem(self) -> bool {
        match self {
            Self::Voice(entry) => !entry.availability.is_loadable(),
            Self::Instrument(entry) => entry.auxiliary.is_none(),
            Self::UnavailableInstrument(_) => true,
        }
    }
}

pub(crate) fn items(app: &App) -> Vec<ResourceItem<'_>> {
    let mut items = Vec::new();
    if let Some(catalog) = app.synthesis.library.catalog() {
        items.extend(catalog.entries.iter().map(ResourceItem::Voice));
    }
    items.extend(
        app.synthesis
            .instruments
            .catalog
            .entries
            .iter()
            .map(ResourceItem::Instrument),
    );
    items.extend(
        app.synthesis
            .instruments
            .catalog
            .unavailable
            .iter()
            .map(ResourceItem::UnavailableInstrument),
    );
    items
}
