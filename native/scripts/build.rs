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
    println!("cargo::rerun-if-changed=native/scripts");
    println!("cargo::rerun-if-changed=native/scripts/build.rs");
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest_dir.join("native/scripts");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let target = env::var("TARGET").unwrap();
    let windows = target.contains("msvc");

    let mut sources = vec![
        "host.c".to_owned(),
        "lua_bridge.c".into(),
        "quickjs/dtoa.c".into(),
        "quickjs/libregexp.c".into(),
        "quickjs/libunicode.c".into(),
        "quickjs/quickjs.c".into(),
    ];
    let mut lua = fs::read_dir(root.join("lua"))
        .expect("Lua source directory")
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|v| v == "c"))
        .collect::<Vec<_>>();
    lua.sort();
    sources.extend(
        lua.iter()
            .map(|p| format!("lua/{}", p.file_name().unwrap().to_string_lossy())),
    );

    let deps_mtime = newest_header_mtime(&root, modified(&manifest_dir.join("native/scripts/build.rs")));
    let mut objects = Vec::with_capacity(sources.len());
    let mut dirty = Vec::new();
    for name in sources {
        let src = root.join(&name);
        let object = output.join(format!(
            "script_{}.{}",
            PathBuf::from(&name).file_stem().unwrap().to_string_lossy(),
            if windows { "obj" } else { "o" }
        ));
        if needs_compile(&src, &object, deps_mtime) {
            dirty.push((name, src, object.clone()));
        }
        objects.push(object);
    }

    let rebuilt = !dirty.is_empty();
    if rebuilt {
        let workers = thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(dirty.len());
        let next = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some((name, src, object)) = dirty.get(index) else {
                        break;
                    };
                    let mut compiler = if windows {
                        let mut command = find_msvc_tools::find(&target, "cl.exe")
                            .expect("Script engine requires MSVC");
                        command
                            .args([
                                "/nologo",
                                "/c",
                                "/O2",
                                "/MD",
                                "/std:c11",
                                "/experimental:c11atomics",
                                "/D_CRT_SECURE_NO_WARNINGS",
                                "/DWIN32_LEAN_AND_MEAN",
                                "/D_WIN32_WINNT=0x0601",
                                "/wd4244",
                                "/wd4267",
                            ])
                            .arg(format!("/Fo{}", object.display()));
                        command
                    } else {
                        let mut command =
                            Command::new(env::var_os("CC").unwrap_or_else(|| "cc".into()));
                        if target.contains("apple") {
                            let arch = if target.starts_with("aarch64") { "arm64" } else { "x86_64" };
                            command.args(["-arch", arch]).env(
                                "MACOSX_DEPLOYMENT_TARGET",
                                env::var_os("MACOSX_DEPLOYMENT_TARGET")
                                    .unwrap_or_else(|| "11.0".into()),
                            );
                        }
                        command
                            .args(["-c", "-O2", "-std=c11", "-fPIC", "-D_GNU_SOURCE"])
                            .arg("-o")
                            .arg(object);
                        command
                    };
                    if name.starts_with("lua/") {
                        if windows {
                            compiler.arg("/DLUA_USE_WINDOWS");
                        } else if target.contains("apple") {
                            compiler.arg("-DLUA_USE_MACOSX");
                        } else if target.contains("linux") {
                            compiler.arg("-DLUA_USE_LINUX");
                        }
                    }
                    assert!(
                        compiler.arg(src).status().expect("compile script engine").success(),
                        "Script source compilation failed: {name}"
                    );
                });
            }
        });
    }

    let archive_path = output.join(if windows {
        "mewsynthvx_scripts.lib"
    } else {
        "libmewsynthvx_scripts.a"
    });
    let archive_mtime = modified(&archive_path);
    let needs_archive = rebuilt
        || archive_mtime.is_none()
        || objects
            .iter()
            .any(|obj| modified(obj).is_none_or(|t| t > archive_mtime.unwrap()));
    if needs_archive {
        if windows {
            let mut archive = find_msvc_tools::find(&target, "lib.exe")
                .expect("Script engine requires MSVC librarian");
            assert!(
                archive
                    .arg("/nologo")
                    .arg(format!("/OUT:{}", archive_path.display()))
                    .args(&objects)
                    .status()
                    .unwrap()
                    .success()
            );
        } else {
            assert!(
                Command::new(env::var_os("AR").unwrap_or_else(|| "ar".into()))
                    .arg("crs")
                    .arg(&archive_path)
                    .args(&objects)
                    .status()
                    .unwrap()
                    .success()
            );
        }
    }
    if !windows {
        println!("cargo::rustc-link-lib=m");
        if target.contains("linux") {
            println!("cargo::rustc-link-lib=dl");
        }
    }
    println!("cargo::rustc-link-search=native={}", output.display());
    println!("cargo::rustc-link-lib=static=mewsynthvx_scripts");
}
