use std::{collections::BTreeMap, fs::File, io::Read, path::{Path, PathBuf}, sync::{Mutex, OnceLock}};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;
use super::super::{Result, VoiceError};

struct Entry { digest: [u8;32], key: Zeroizing<u64> }
static KEYS: OnceLock<Mutex<BTreeMap<PathBuf, Entry>>> = OnceLock::new();

fn source(path: &Path) -> Result<(PathBuf,[u8;32])> {
    let path = path.canonicalize()?;
    let file = File::open(&path)?;
    if !file.metadata()?.is_file() { return Err(VoiceError::new("The session source is not a file")); }
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(1024*1024+1).read_to_end(&mut bytes)?;
    if bytes.len() > 1024*1024 { return Err(VoiceError::new("The selected session file exceeds 1 MiB.")); }
    Ok((path,Sha256::digest(&*bytes).into()))
}

pub(super) fn remember(path: &Path, key: u64) -> Result<()> {
    let (path,digest) = source(path)?;
    let mut keys = KEYS.get_or_init(Mutex::default).lock().map_err(|_| VoiceError::new("Temporary session key state is unavailable"))?;
    if keys.len() >= 8 && !keys.contains_key(&path) { keys.clear(); }
    keys.insert(path, Entry {digest,key:Zeroizing::new(key)});
    Ok(())
}

pub(super) fn get(path: &Path) -> Result<Option<Zeroizing<u64>>> {
    let Some(keys) = KEYS.get() else {return Ok(None)};
    let (path,digest) = source(path)?;
    let keys = keys.lock().map_err(|_| VoiceError::new("Temporary session key state is unavailable"))?;
    Ok(keys.get(&path).filter(|e| e.digest==digest).map(|e| Zeroizing::new(*e.key)))
}
