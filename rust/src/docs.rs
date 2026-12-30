// Finds what Google Docs keeps in a profile for use offline. Chrome numbers
// each website's folder under "File System" and lists the numbers in a small
// LevelDB database, "Origins". Only the pictures among those files are named:
// Docs fetches them again, and nothing makes them smaller. Anything that
// cannot be read for certain is not named, so it stays in the backup.
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::Path;

const DOCS: &[u8] = b"ORIGIN:https_docs.google.com_0";

pub fn folders(profile: &Path) -> HashSet<String> {
    let mut found = HashSet::new();
    for entry in fs::read_dir(profile.join("File System").join("Origins")).into_iter().flatten().flatten() {
        let path = entry.path();
        let kind = crate::util::extension(&path);
        if !(kind == ".ldb" || kind == ".log") || entry.metadata().map_or(true, |m| m.len() > 8 << 20) {
            continue;
        }
        let Ok(data) = fs::read(&path) else { continue };
        if kind == ".log" {
            in_log(&data, &mut found);
        } else {
            let _ = in_table(&data, &mut found);
        }
    }
    found
}

pub fn is_picture(file: &Path) -> bool {
    let mut start = [0u8; 12];
    let read = fs::File::open(file).and_then(|mut f| f.read_exact(&mut start));
    read.is_ok()
        && (start.starts_with(b"\x89PNG\r\n\x1a\n")
            || start.starts_with(b"\xff\xd8\xff")
            || start.starts_with(b"GIF8")
            || (start.starts_with(b"RIFF") && start.ends_with(b"WEBP")))
}

fn keep(value: &[u8], found: &mut HashSet<String>) {
    if value.len() >= 3 && value.len() < 10 && value.iter().all(u8::is_ascii_digit) {
        found.insert(String::from_utf8_lossy(value).into_owned());
    }
}

fn number(data: &mut &[u8]) -> Option<usize> {
    let mut value = 0u64;
    for shift in (0..35).step_by(7) {
        let (first, rest) = data.split_first()?;
        *data = rest;
        value |= u64::from(first & 0x7f) << shift;
        if first & 0x80 == 0 {
            return usize::try_from(value).ok();
        }
    }
    None
}

fn in_log(data: &[u8], found: &mut HashSet<String>) {
    for at in 0..data.len().saturating_sub(DOCS.len()) {
        if data[at..].starts_with(DOCS) {
            let mut rest = &data[at + DOCS.len()..];
            if let Some(value) = number(&mut rest).and_then(|size| rest.get(..size)) {
                keep(value, found);
            }
        }
    }
}

fn block(data: &[u8], handle: &mut &[u8]) -> Option<Vec<u8>> {
    let (at, size) = (number(handle)?, number(handle)?);
    let end = at.checked_add(size)?;
    match data.get(end)? {
        0 => Some(data.get(at..end)?.to_vec()),
        1 => snap::raw::Decoder::new().decompress_vec(data.get(at..end)?).ok(),
        _ => None,
    }
}

// Each entry leaves out what its key shares with the one before it.
fn entries(block: &[u8]) -> Option<Vec<(Vec<u8>, Vec<u8>)>> {
    let restarts = u32::from_le_bytes(block.get(block.len().checked_sub(4)?..)?.try_into().ok()?) as usize;
    let mut rest = block.get(..block.len().checked_sub(restarts.checked_mul(4)?.checked_add(4)?)?)?;
    let (mut all, mut key) = (Vec::new(), Vec::new());
    while !rest.is_empty() {
        let (shared, own, size) = (number(&mut rest)?, number(&mut rest)?, number(&mut rest)?);
        key.truncate(shared);
        key.extend_from_slice(rest.get(..own)?);
        rest = &rest[own..];
        all.push((key.clone(), rest.get(..size)?.to_vec()));
        rest = &rest[size..];
    }
    Some(all)
}

fn in_table(data: &[u8], found: &mut HashSet<String>) -> Option<()> {
    let mut footer = data.get(data.len().checked_sub(48)?..)?;
    let _ = (number(&mut footer)?, number(&mut footer)?);
    for (_, handle) in entries(&block(data, &mut footer)?)? {
        for (key, value) in entries(&block(data, &mut &handle[..])?)? {
            // Eight bytes of LevelDB's own follow the key.
            if key.len() == DOCS.len() + 8 && key.starts_with(DOCS) {
                keep(&value, found);
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_folder_of_google_docs_only() {
        let entry = |shared: u8, own: &[u8], value: &[u8]| [&[shared, own.len() as u8, value.len() as u8], own, value].concat();
        let end = [0u8, 0, 0, 0, 1, 0, 0, 0];
        let rows = [
            entry(0, b"ORIGIN:https_claude.ai_0\x01\0\0\0\0\0\0\0", b"000"),
            entry(13, b"docs.google.com_0\x01\0\0\0\0\0\0\0", b"001"),
        ];
        let packed = snap::raw::Encoder::new().compress_vec(&[&rows.concat()[..], &end].concat()).unwrap();
        let index = [&entry(0, b"z", &[0, packed.len() as u8])[..], &end].concat();
        let mut footer = vec![0, 0, packed.len() as u8 + 5, index.len() as u8];
        footer.resize(48, 0);
        let table = [&packed[..], &[1, 0, 0, 0, 0], &index, &[0; 5], &footer].concat();
        let mut found = HashSet::new();
        assert!(in_table(&table, &mut found).is_some());
        assert_eq!(found, HashSet::from(["001".to_string()]));

        let mut found = HashSet::new();
        in_log(b"..\x20ORIGIN:https_docs.google.com_0\x03007\x01\x18ORIGIN:https_claude.ai_0\x03008", &mut found);
        assert_eq!(found, HashSet::from(["007".to_string()]));
        // Damaged: nothing is named, and nothing breaks.
        for cut in 0..table.len() {
            let _ = in_table(&table[..cut], &mut HashSet::new());
        }
    }
}
