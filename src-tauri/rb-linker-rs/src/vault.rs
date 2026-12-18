//! User-scoped DPAPI storage. Never fall back to a plain-text credential cache.
use anyhow::{Context, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::{fs, io::Write, path::Path};

#[cfg(windows)]
fn transform(input: &mut [u8], protect: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len().try_into()?,
        pbData: input.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // DPAPI allocates the result with LocalAlloc. Copy it before releasing it.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &data,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(bytes)
    }
}

#[cfg(not(windows))]
fn transform(_: &mut [u8], _: bool) -> Result<Vec<u8>> {
    anyhow::bail!("RB-Linker 凭据存储需要 Windows")
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let mut bytes = match fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    Ok(Some(serde_json::from_slice(&transform(
        &mut bytes, false,
    )?)?))
}

pub fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = transform(&mut serde_json::to_vec(value)?, true)?;
    let parent = path.parent().context("RB-Linker 配置路径无效")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
