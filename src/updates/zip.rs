//! Taking one file out of a zip that is already in memory: only the entry asked for by its exact name, with its size
//! bounded before and while it is unpacked. Nothing is written anywhere here, and no other entry is looked into.
//!
//! What is read is the list at the end of the zip (the central directory), as Windows and `tar.exe` write it. What is odd
//! is refused: more than one entry of that name, encryption, a way of packing other than none or deflate, the sizes of
//! the 64-bit extension, and anything that points outside the file.

use std::io::Read as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bad {
    /// Not a zip, or one that points where there is nothing.
    Unreadable,
    Missing,
    Twice,
    TooBig,
    /// Encrypted, packed some other way, or not what it says it is.
    Strange,
}

/// The end record, without the comment.
const END: usize = 22;

fn number<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], Bad> {
    let slice = bytes.get(at..at.checked_add(N).ok_or(Bad::Unreadable)?).ok_or(Bad::Unreadable)?;
    slice.try_into().map_err(|_| Bad::Unreadable)
}

fn short(bytes: &[u8], at: usize) -> Result<usize, Bad> {
    Ok(usize::from(u16::from_le_bytes(number(bytes, at)?)))
}

fn long(bytes: &[u8], at: usize) -> Result<u32, Bad> {
    Ok(u32::from_le_bytes(number(bytes, at)?))
}

/// Where the end record is: the last one whose comment reaches exactly the end of the file.
fn end_of(zip: &[u8]) -> Result<usize, Bad> {
    let last = zip.len().checked_sub(END).ok_or(Bad::Unreadable)?;
    let first = last.saturating_sub(usize::from(u16::MAX));
    (first..=last)
        .rev()
        .find(|&at| zip[at..at + 4] == *b"PK\x05\x06" && short(zip, at + 20) == Ok(zip.len() - at - END))
        .ok_or(Bad::Unreadable)
}

struct Entry {
    flags: usize,
    method: usize,
    crc: u32,
    packed: u32,
    size: u32,
    at: u32,
}

/// The one entry of that name in the list.
fn entry(zip: &[u8], name: &str) -> Result<Entry, Bad> {
    let end = end_of(zip)?;
    let (entries, mut at) = (short(zip, end + 10)?, long(zip, end + 16)? as usize);
    let mut found = None;
    for _ in 0..entries {
        if number(zip, at)? != *b"PK\x01\x02" {
            return Err(Bad::Unreadable);
        }
        let (named, extra, comment) = (short(zip, at + 28)?, short(zip, at + 30)?, short(zip, at + 32)?);
        let its_name = zip.get(at + 46..at + 46 + named).ok_or(Bad::Unreadable)?;
        if its_name == name.as_bytes() {
            if found.is_some() {
                return Err(Bad::Twice);
            }
            found = Some(Entry {
                flags: short(zip, at + 8)?,
                method: short(zip, at + 10)?,
                crc: long(zip, at + 16)?,
                packed: long(zip, at + 20)?,
                size: long(zip, at + 24)?,
                at: long(zip, at + 42)?,
            });
        }
        at += 46 + named + extra + comment;
    }
    found.ok_or(Bad::Missing)
}

/// The file of that name, whole, if it is no bigger than `most`.
pub fn takes(zip: &[u8], name: &str, most: u64) -> Result<Vec<u8>, Bad> {
    let entry = entry(zip, name)?;
    if entry.packed == u32::MAX || entry.size == u32::MAX || entry.at == u32::MAX || entry.flags & 1 != 0 {
        return Err(Bad::Strange);
    }
    let size = u64::from(entry.size);
    if size == 0 {
        return Err(Bad::Strange);
    }
    if size > most {
        return Err(Bad::TooBig);
    }
    let at = entry.at as usize;
    if number(zip, at)? != *b"PK\x03\x04" {
        return Err(Bad::Unreadable);
    }
    // The name and the extra field of this header need not measure what those in the list do.
    let from = at + 30 + short(zip, at + 26)? + short(zip, at + 28)?;
    let to = from.checked_add(entry.packed as usize).ok_or(Bad::Unreadable)?;
    let packed = zip.get(from..to).ok_or(Bad::Unreadable)?;
    let out = match entry.method {
        0 => packed.to_vec(),
        8 => {
            let mut out = Vec::with_capacity(size as usize);
            // One byte more than it says: enough to tell that it says less than it is, and no more.
            let mut unpacked = flate2::read::DeflateDecoder::new(packed).take(size + 1);
            unpacked.read_to_end(&mut out).map_err(|_| Bad::Unreadable)?;
            out
        }
        _ => return Err(Bad::Strange),
    };
    let mut crc = flate2::Crc::new();
    crc.update(&out);
    if out.len() as u64 != size || crc.sum() != entry.crc {
        return Err(Bad::Strange);
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use std::io::Write as _;

    use super::*;

    /// A zip as `tar.exe` makes them, or one that lies: `claims` is the size said of an entry, if not its own.
    pub fn zip_of(entries: &[(&str, &[u8])], claims: Option<u32>) -> Vec<u8> {
        let (mut zip, mut list) = (vec![], vec![]);
        for (name, content) in entries {
            let mut packer = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
            packer.write_all(content).unwrap();
            let packed = packer.finish().unwrap();
            let mut crc = flate2::Crc::new();
            crc.update(content);
            let at = zip.len() as u32;
            let size = claims.unwrap_or(content.len() as u32);
            let fields: Vec<u8> = [
                &8_u16.to_le_bytes()[..],
                &0_u32.to_le_bytes(),
                &crc.sum().to_le_bytes(),
                &(packed.len() as u32).to_le_bytes(),
                &size.to_le_bytes(),
                &(name.len() as u16).to_le_bytes(),
            ]
            .concat();
            zip.extend([&b"PK\x03\x04"[..], &[20, 0, 0, 0], &fields, &[0, 0], name.as_bytes(), &packed].concat());
            list.extend([&b"PK\x01\x02"[..], &[20, 0, 20, 0, 0, 0], &fields, &[0; 12], &at.to_le_bytes()].concat());
            list.extend(name.as_bytes());
        }
        let (at, long) = (zip.len() as u32, list.len() as u32);
        let count = (entries.len() as u16).to_le_bytes();
        zip.extend(list);
        zip.extend(
            [&b"PK\x05\x06"[..], &[0; 4], &count, &count, &long.to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat(),
        );
        zip
    }

    const WANTED: &str = "kiri-0.6.0/kiri.exe";

    #[test]
    fn only_the_program_is_taken() {
        let zip = zip_of(&[("kiri-0.6.0/README.txt", b"read me"), (WANTED, b"MZ the program")], None);
        assert_eq!(takes(&zip, WANTED, 1 << 20).unwrap(), b"MZ the program");
    }

    #[test]
    fn a_name_with_a_path_in_it_is_not_the_program() {
        for name in ["..\\kiri.exe", "kiri-0.6.0/../kiri.exe", "../kiri-0.6.0/kiri.exe", "/kiri-0.6.0/kiri.exe", "kiri.exe"] {
            assert_eq!(takes(&zip_of(&[(name, b"MZ evil")], None), WANTED, 1 << 20), Err(Bad::Missing), "{name}");
        }
        let both = zip_of(&[("../../evil.exe", b"MZ evil"), (WANTED, b"MZ good")], None);
        assert_eq!(takes(&both, WANTED, 1 << 20).unwrap(), b"MZ good");
    }

    #[test]
    fn a_bomb_is_not_unpacked() {
        let big = vec![0; 4 << 20];
        // It says how big it is, and that is too big.
        assert_eq!(takes(&zip_of(&[(WANTED, &big)], None), WANTED, 1 << 20), Err(Bad::TooBig));
        // It says it is small, and is not: it stops one byte past what it says.
        assert_eq!(takes(&zip_of(&[(WANTED, &big)], Some(100)), WANTED, 1 << 20), Err(Bad::Strange));
    }

    #[test]
    fn without_the_program_twice_or_broken_there_is_nothing() {
        assert_eq!(takes(&zip_of(&[("kiri-0.6.0/README.txt", b"x")], None), WANTED, 100), Err(Bad::Missing));
        assert_eq!(takes(&zip_of(&[(WANTED, b"a"), (WANTED, b"b")], None), WANTED, 100), Err(Bad::Twice));
        assert_eq!(takes(b"not a zip at all, not even close", WANTED, 100), Err(Bad::Unreadable));
        assert_eq!(takes(b"", WANTED, 100), Err(Bad::Unreadable));
        let zip = zip_of(&[(WANTED, b"MZ the program")], None);
        assert_eq!(takes(&zip[..zip.len() - 3], WANTED, 100), Err(Bad::Unreadable));
        let mut changed = zip.clone();
        changed[40 + WANTED.len()] ^= 0xFF;
        assert!(takes(&changed, WANTED, 100).is_err());
    }

    /// The zip of a release is made with Windows' own `tar.exe` (`repartir/hacer.mjs`).
    #[test]
    fn a_zip_made_by_tar_is_read() {
        let folder = std::env::temp_dir().join(format!("kiri-zip-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("kiri-0.6.0")).unwrap();
        let program: Vec<u8> = (0..300_000_u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(folder.join("kiri-0.6.0/kiri.exe"), &program).unwrap();
        let tar = format!("{}\\System32\\tar.exe", std::env::var("SystemRoot").unwrap());
        let made = crate::motor::orden_sin_ventana(tar.as_ref())
            .args(["-a", "-c", "-f", "kiri.zip", "kiri-0.6.0"])
            .current_dir(&folder)
            .status()
            .unwrap();
        assert!(made.success());
        let zip = std::fs::read(folder.join("kiri.zip")).unwrap();
        assert_eq!(takes(&zip, WANTED, 1 << 20).unwrap(), program);
        std::fs::remove_dir_all(folder).ok();
    }
}
