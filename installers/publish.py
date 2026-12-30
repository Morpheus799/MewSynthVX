"""Publish Windows x64 (installer and portable ZIP) and macOS arm64."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib
import zipfile


repo = os.environ["GITHUB_REPOSITORY"]
files = {
    "windows-2025": "MewSynthVX-windows-x86_64.exe",
    "macos-arm64": "MewSynthVX-macos-arm64.pkg",
}


def api(endpoint, method="GET", **fields):
    result = subprocess.run(
        ["gh", "api", f"repos/{repo}/{endpoint}", "-X", method, *(["--input", "-"] if fields else [])],
        input=json.dumps(fields) if fields else "",
        text=True, check=True, stdout=subprocess.PIPE,
    )
    return json.loads(result.stdout)


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def release_version(text):
    workspace = tomllib.loads(text)["workspace"]
    number = workspace["package"]["version"]
    name = workspace["metadata"]["mewsynthvx"]["version-name"]
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", number), "Expected a numeric workspace version")
    require(re.fullmatch(re.escape(number) + r"(?:-[A-Za-z0-9.-]+)?(?:\+[A-Za-z0-9.-]+)?", name),
            "Release name must use the workspace version")
    return number, name


def source():
    run_id = os.environ.get("SOURCE_RUN")
    if not run_id:
        return os.environ["GITHUB_SHA"], os.environ["GITHUB_REF_NAME"]
    require(run_id.isdecimal(), "Invalid workflow run ID")
    run = api(f"actions/runs/{run_id}")
    require(run["path"] == ".github/workflows/release.yml"
            and run["head_repository"]["full_name"] == repo
            and run["head_branch"] == "master"
            and run["event"] == "workflow_dispatch"
            and run["conclusion"] == "success", "Expected a successful master build")
    # Manual builds use separate artifact names. Never promote a fast run.
    artifacts = api(f"actions/runs/{run_id}/artifacts?per_page=100")["artifacts"]
    names = {item["name"] for item in artifacts if not item["expired"]}
    require(not any(name.startswith("fast-") for name in names),
            "Fast builds cannot be published. Select profile=release and platform=all.")
    require(set(files) <= names, "Expected a complete release build for Windows and macOS arm64")
    sha = run["head_sha"]
    manifest = subprocess.check_output([
        "gh", "api", f"repos/{repo}/contents/Cargo.toml?ref={sha}",
        "-H", "Accept: application/vnd.github.raw+json",
    ], text=True)
    version = release_version(manifest)
    require(version == release_version(Path("Cargo.toml").read_text(encoding="utf-8")),
            "Build and checkout must have the same Cargo version and release name")
    return sha, "v" + version[1]


def main():
    sha, tag = source()
    _, version_name = release_version(Path("Cargo.toml").read_text(encoding="utf-8"))
    require(tag == "v" + version_name, f"Expected tag v{version_name}, got {tag}")
    for manifest in [Path("Cargo.toml"), *Path("crates").glob("mewsynthvx*/Cargo.toml")]:
        package = tomllib.loads(manifest.read_text(encoding="utf-8"))["package"]
        require(package["version"] == {"workspace": True}, f"{manifest} must inherit the workspace version")
    paths = [Path("dist", platform, name) for platform, name in files.items()]
    portable = Path("dist", "windows-2025", "MewSynthVX-windows-x86_64-portable.zip")
    with zipfile.ZipFile(portable) as archive:
        required = {"MewSynthVX.exe", "MewSynthVX.Cli.exe", "std-resources/r1/r1_llsm2.dll", "LICENSE", "THIRD-PARTY-NOTICES.txt"}
        names = set(archive.namelist())
        require(required <= names and all(name in required or name.startswith("std-resources/") for name in names),
                "Unexpected portable package contents")
        require(archive.testzip() is None, "Damaged portable ZIP")
        for name in ("MewSynthVX.exe", "MewSynthVX.Cli.exe", "std-resources/r1/r1_llsm2.dll"):
            with archive.open(name) as member:
                require(member.read(2) == b"MZ", f"Invalid portable binary: {name}")
    paths.append(portable)
    digests = {}
    for path in paths:
        with path.open("rb") as stream:
            header = stream.read(12)
            expected = {".exe": b"MZ", ".pkg": b"xar!", ".zip": b"PK\x03\x04"}
            require(header.startswith(expected[path.suffix]), f"Invalid installer {path}")
            stream.seek(0)
            digests[path.name] = "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()

    title = f"MewSynthVX {version_name}"
    releases = api("releases?per_page=100")
    draft = next((r for r in releases if r["tag_name"] == tag), None)
    if draft:
        require(draft["draft"] and draft["target_commitish"] == sha,
                "Release already public or points at another commit")
    else:
        notes_file = Path("installers", "notes", f"{tag}.md")
        intro = ("On Windows, extract the portable ZIP to use the editor without file associations. "
                 "Choose the EXE installer to register the editor for .rvp files or install VST3 and ARA. "
                 "Close your DAW before updating plug-ins. "
                 "The macOS package targets Apple silicon. Windows and macOS installers are unsigned.\n\n")
        if notes_file.is_file():
            body = notes_file.read_text(encoding="utf-8")
        else:
            notes = api("releases/generate-notes", "POST", tag_name=tag, target_commitish=sha)
            body = intro + notes["body"]
        draft = api("releases", "POST", tag_name=tag, target_commitish=sha,
                    name=title, draft=True, body=body)

    uploaded = {a["name"]: a["digest"] for a in draft["assets"]}
    for path in paths:
        if uploaded.get(path.name) == digests[path.name]:
            continue
        subprocess.run(["gh", "release", "upload", tag, str(path), "--clobber"], check=True)
    endpoint = f"releases/{draft['id']}"
    assets = api(endpoint)["assets"]
    require({a["name"]: a["digest"] for a in assets if a["state"] == "uploaded"} == digests,
            "Release package set or SHA-256 mismatch")
    release = api(endpoint, "PATCH", tag_name=tag, name=title, draft=False, prerelease=False, make_latest="true")
    print(release["html_url"])


if __name__ == "__main__":
    main()
