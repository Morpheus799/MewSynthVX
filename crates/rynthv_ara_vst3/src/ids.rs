use vst3::{Steinberg::TUID, uid};

/// MewSynthVX ARA2 FX Processor CID `{4D455753-4856-4131-9E2B-5C3DA0010001}`.
pub const PROCESSOR_CID: TUID = uid(0x4D45_5753, 0x4856_4131, 0x9E2B_5C3D, 0xA001_0001);

/// MewSynthVX ARA2 FX Controller CID `{4D455753-4856-4132-9E2B-5C3DA0010002}`.
pub const CONTROLLER_CID: TUID = uid(0x4D45_5753, 0x4856_4132, 0x9E2B_5C3D, 0xA001_0002);

/// MewSynthVX ARA Main Factory Class CID `{4D455753-4856-4133-9E2B-5C3DA0010003}`.
pub const ARA_MAIN_FACTORY_CID: TUID = uid(0x4D45_5753, 0x4856_4133, 0x9E2B_5C3D, 0xA001_0003);

/// MewSynthVX ARA Compatibility Class CID `{4D455753-4856-4134-9E2B-5C3DA0010004}`.
pub const COMPATIBILITY_CID: TUID = uid(0x4D45_5753, 0x4856_4134, 0x9E2B_5C3D, 0xA001_0004);

pub const PLUGIN_NAME: &str = "MewSynthVX ARA";
pub const CONTROLLER_NAME: &str = "MewSynthVX ARA Controller";
pub const ARA_FACTORY_CLASS_NAME: &str = "MewSynthVX ARA Main Factory";
pub const COMPATIBILITY_NAME: &str = "MewSynthVX ARA Compatibility";
pub const VENDOR_NAME: &str = "Morpheus799";
pub const VENDOR_URL: &str = "https://github.com/Morpheus799/MewSynthVX";
pub const VENDOR_EMAIL: &str = "";
pub const VERSION_STR: &str = env!("CARGO_PKG_VERSION");
pub const SDK_VERSION_STR: &str = "VST 3.7.9";
