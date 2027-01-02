use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::SystemTime,
};

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

fn newest_header_mtime(dir: &Path, mut latest: Option<SystemTime>) -> Option<SystemTime> {
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            latest = newest_header_mtime(&path, latest);
        } else if path.extension().is_some_and(|ext| ext == "h")
            && let Some(mtime) = modified(&path)
        {
            latest = Some(latest.map_or(mtime, |prev| prev.max(mtime)));
        }
    }
    latest
}

fn needs_compile(src: &Path, obj: &Path, deps_mtime: Option<SystemTime>) -> bool {
    let Some(obj_mtime) = modified(obj) else {
        return true;
    };
    if modified(src).is_none_or(|t| t > obj_mtime) {
        return true;
    }
    deps_mtime.is_some_and(|t| t > obj_mtime)
}

pub fn build() {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let source = root.join("native/r1");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();
    let windows = target.contains("msvc");
    let compiler = || find_msvc_tools::find(&target, "cl.exe").expect("R1 native renderer requires MSVC");
    let cc = || {
        let mut command = Command::new(env::var_os("CC").unwrap_or_else(|| "cc".into()));
        if target.contains("apple") {
            let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
            command.args(["-arch", arch]).env(
                "MACOSX_DEPLOYMENT_TARGET",
                env::var_os("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|| "11.0".into()),
            );
        }
        command
    };
    let mut names = vec!["r1_llsm2.c".to_owned()];
    if windows {
        names.push("r1_math.c".to_owned());
    }
    for name in ["container", "frame", "dsputils", "llsmutils", "layer0", "layer1", "coder", "llsmrt"] {
        names.push(format!("vendor/libllsm2/{name}.c"));
    }
    names.extend(
        [
            "vendor/external/ciglet/ciglet.c",
            "vendor/external/ciglet/external/fftsg_h.c",
            "vendor/external/ciglet/external/fast_median.c",
        ]
        .map(String::from),
    );
    println!("cargo::rerun-if-changed=native/r1");
    println!("cargo::rerun-if-changed=native/build.rs");

    let deps_mtime = newest_header_mtime(&source, modified(&root.join("native/build.rs")));
    let mut objects = Vec::with_capacity(names.len());
    let mut dirty = Vec::new();
    for name in names {
        let file = source.join(&name);
        let object = output.join(format!(
            "r1_{}.{}",
            file.file_stem().unwrap().to_string_lossy(),
            if windows { "obj" } else { "o" }
        ));
        if needs_compile(&file, &object, deps_mtime) {
            dirty.push((name, file, object.clone()));
        }
        objects.push(object);
    }

    let rebuilt = !dirty.is_empty();
    if rebuilt {
        let workers = thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(dirty.len());
        let next = AtomicUsize::new(0);
        let include_dir = source.join("vendor/external");
        thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some((name, file, object)) = dirty.get(index) else {
                        break;
                    };
                    let mut command = if windows {
                        let mut command = compiler();
                        command
                            .args([
                                "/nologo",
                                "/c",
                                "/O2",
                                "/MT",
                                "/std:c11",
                                "/fp:strict",
                                "/DFP_TYPE=float",
                                "/D_USE_MATH_DEFINES",
                                "/DNOMINMAX",
                                "/D_CRT_SECURE_NO_WARNINGS",
                                "/U__SSE2__",
                            ])
                            .arg(format!("/I{}", include_dir.display()))
                            .arg(format!("/Fo{}", object.display()));
                        command
                    } else {
                        let mut command = cc();
                        command
                            .args([
                                "-c",
                                "-O2",
                                "-std=c11",
                                "-fPIC",
                                "-ffp-contract=off",
                                "-DFP_TYPE=float",
                                "-D_GNU_SOURCE",
                                "-U__SSE2__",
                            ])
                            .arg(format!("-I{}", include_dir.display()))
                            .arg("-o")
                            .arg(object);
                        command
                    };
                    assert!(
                        command.arg(file).status().expect("compile R1 renderer").success(),
                        "R1 native source compilation failed: {name}"
                    );
                });
            }
        });
    }

    let name = if windows {
        "r1_llsm2.dll"
    } else if target.contains("apple") {
        "libr1_llsm2.dylib"
    } else {
        "libr1_llsm2.so"
    };
    let library = output.join(name);
    let lib_mtime = modified(&library);
    let needs_link = rebuilt
        || lib_mtime.is_none()
        || objects
            .iter()
            .any(|obj| modified(obj).is_none_or(|t| t > lib_mtime.unwrap()));
    if needs_link {
        let status = if windows {
            compiler()
                .args(["/nologo", "/LD", "/MT"])
                .args(&objects)
                .arg(format!("/Fe:{}", library.display()))
                .args(["/link", "/INCREMENTAL:NO", "/OPT:REF", "/OPT:ICF"])
                .status()
        } else {
            cc().arg("-shared")
                .arg("-o")
                .arg(&library)
                .args(&objects)
                .arg("-lm")
                .status()
        }
        .expect("link R1 renderer");
        assert!(status.success(), "R1 native link failed");
    }

    let profile = output.ancestors().nth(3).expect("Cargo profile output directory");
    let destination = profile.join("std-resources/r1").join(name);
    let dst_mtime = modified(&destination);
    let fresh_lib_mtime = modified(&library);
    if needs_link || dst_mtime.is_none() || fresh_lib_mtime.is_some_and(|t| t > dst_mtime.unwrap()) {
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::copy(&library, &destination).expect("install R1 renderer beside fixed-target application");
    }
}
