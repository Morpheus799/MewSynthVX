use super::{run, write_if_changed};
use std::{
    ffi::c_void,
    path::Path,
    process::Command,
    ptr,
};

const PLIST: &str = include_str!("macos.plist");

pub(super) fn register(executable: &Path) -> Result<(), String> {
    let target = executable.to_str().ok_or("Executable path is not UTF-8")?;
    if target.contains(['\n', '\r']) {
        return Err("Executable path contains a newline".into());
    }
    let target = target.replace('\\', "\\\\").replace('"', "\\\"");
    // Finder sends open-document AppleEvents instead of argv to an app bundle.
    // An AppleScript droplet receives those events and forwards quoted paths to
    // the editor without changing signed distribution bundles.
    let source = format!(
        r#"property editorPath : "{target}"
on run
    do shell script (quoted form of editorPath & " >/dev/null 2>&1 &")
end run
on open projectFiles
    repeat with projectFile in projectFiles
        set projectPath to POSIX path of projectFile
        do shell script (quoted form of editorPath & " " & quoted form of projectPath & " >/dev/null 2>&1 &")
    end repeat
end open
"#
    );
    let directory = crate::platform::settings_directory()?.join("file-association");
    let bundle = directory.join("MewSynthVX.app");
    let stamp = directory.join("registration");
    let identity = format!("{source}\n{PLIST}");
    if std::fs::read(&stamp).ok().as_deref() == Some(identity.as_bytes())
        && bundle.join("Contents/MacOS/applet").is_file()
        && std::fs::read(bundle.join("Contents/Info.plist"))
            .ok()
            .as_deref()
            == Some(PLIST.as_bytes())
    {
        return Ok(());
    }
    let script = directory.join("launcher.applescript");
    write_if_changed(&script, source.as_bytes())?;
    run(Command::new("/usr/bin/osacompile")
        .arg("-o")
        .arg(&bundle)
        .arg(&script))?;
    write_if_changed(&bundle.join("Contents/Info.plist"), PLIST.as_bytes())?;
    run(Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(&bundle))?;
    register_bundle(&bundle)?;
    write_if_changed(&stamp, identity.as_bytes())?;
    Ok(())
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        bytes: *const u8,
        length: isize,
        is_directory: u8,
    ) -> *const c_void;
    fn CFRelease(value: *const c_void);
}
#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn LSRegisterURL(url: *const c_void, update: u8) -> i32;
}

struct OwnedCf(*const c_void);
impl Drop for OwnedCf {
    fn drop(&mut self) {
        unsafe {
            CFRelease(self.0);
        }
    }
}
impl OwnedCf {
    fn checked(value: *const c_void) -> Result<Self, String> {
        if value.is_null() {
            Err("Could not allocate Launch Services registration data".into())
        } else {
            Ok(Self(value))
        }
    }
}

fn register_bundle(bundle: &Path) -> Result<(), String> {
    let path = bundle.as_os_str().as_encoded_bytes();
    let url = OwnedCf::checked(unsafe {
        CFURLCreateFromFileSystemRepresentation(ptr::null(), path.as_ptr(), path.len() as isize, 1)
    })?;
    let status = unsafe { LSRegisterURL(url.0, 1) };
    if status != 0 {
        return Err(format!("Launch Services registration failed ({status})"));
    }
    Ok(())
}
