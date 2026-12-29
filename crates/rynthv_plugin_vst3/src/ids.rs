use vst3::{Steinberg::TUID, uid};

/// MewSynthVX VST3 Instrument Processor CID `{4D455753-4856-5031-8F1A-4B2C90010001}`.
pub const PROCESSOR_CID: TUID = uid(0x4D45_5753, 0x4856_5031, 0x8F1A_4B2C, 0x9001_0001);

/// MewSynthVX VST3 Instrument Controller CID `{4D455753-4856-4331-8F1A-4B2C90010002}`.
pub const CONTROLLER_CID: TUID = uid(0x4D45_5753, 0x4856_4331, 0x8F1A_4B2C, 0x9001_0002);

/// MewSynthVX VST3 Instrument Compatibility CID `{4D455753-4856-4D31-8F1A-4B2C90010003}`.
pub const COMPATIBILITY_CID: TUID = uid(0x4D45_5753, 0x4856_4D31, 0x8F1A_4B2C, 0x9001_0003);

pub const PLUGIN_NAME: &str = "MewSynthVX Plugin";
pub const CONTROLLER_NAME: &str = "MewSynthVX Plugin Controller";
pub const COMPATIBILITY_NAME: &str = "MewSynthVX Plugin Compatibility";
pub const VENDOR_NAME: &str = "Morpheus799";
pub const VENDOR_URL: &str = "https://github.com/Morpheus799/MewSynthVX";
pub const VENDOR_EMAIL: &str = "";
pub const VERSION_STR: &str = env!("CARGO_PKG_VERSION");
pub const SDK_VERSION_STR: &str = "VST 3.7.9";
