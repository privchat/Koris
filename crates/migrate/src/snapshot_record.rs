//! Read-only decoder for the record shapes stored in etcd's bbolt buckets.
//! Never exposed to clients. Lengths are checked against the enclosing record.
use super::{permissions, records, SnapshotLease};
type Result<T> = std::result::Result<T, ()>;
fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (v, rest) = input.split_at_checked(n).ok_or(())?;
    *input = rest;
    Ok(v)
}
fn uint(input: &mut &[u8]) -> Result<u64> {
    let mut v = 0;
    for shift in (0..64).step_by(7) {
        let b = take(input, 1)?[0];
        if shift == 63 && b > 1 {
            return Err(());
        }
        v |= ((b & 127) as u64) << shift;
        if b < 128 {
            return Ok(v);
        }
    }
    Err(())
}
pub(super) enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
    Fixed,
}
impl<'a> Field<'a> {
    fn int(self) -> Result<i64> {
        if let Self::Int(x) = self {
            Ok(x as i64)
        } else {
            Err(())
        }
    }
    fn bytes(self) -> Result<&'a [u8]> {
        if let Self::Bytes(x) = self {
            Ok(x)
        } else {
            Err(())
        }
    }
}
pub(super) trait Record: Default {
    fn set(&mut self, n: u64, v: Field<'_>) -> Result<()>;
    fn decode(mut input: &[u8]) -> Result<Self> {
        let mut r = Self::default();
        while !input.is_empty() {
            let tag = uint(&mut input)?;
            if !(8..=u32::MAX as u64).contains(&tag) {
                return Err(());
            }
            let v = match tag & 7 {
                0 => Field::Int(uint(&mut input)?),
                2 => {
                    let len = usize::try_from(uint(&mut input)?).map_err(|_| ())?;
                    Field::Bytes(take(&mut input, len)?)
                }
                1 | 5 => {
                    take(&mut input, if tag & 7 == 1 { 8 } else { 4 })?;
                    Field::Fixed
                }
                _ => return Err(()),
            };
            r.set(tag >> 3, v)?;
        }
        Ok(r)
    }
}
impl Record for SnapshotLease {
    fn set(&mut self, field: u64, v: Field<'_>) -> Result<()> {
        match field {
            1 => self.id = v.int()?,
            2 => self.ttl = v.int()?,
            3 => self.remaining_ttl = v.int()?,
            _ => {}
        }
        Ok(())
    }
}

impl Record for records::KeyValue {
    fn set(&mut self, field: u64, v: Field<'_>) -> Result<()> {
        match field {
            1 => self.key = v.bytes()?.to_vec(),
            2 => self.create_revision = v.int()?,
            3 => self.mod_revision = v.int()?,
            4 => self.version = v.int()?,
            5 => self.value = v.bytes()?.to_vec(),
            6 => self.lease = v.int()?,
            _ => {}
        }
        Ok(())
    }
}

impl Record for permissions::UserAddOptions {
    fn set(&mut self, field: u64, v: Field<'_>) -> Result<()> {
        match field {
            1 => self.no_password = v.int()? != 0,
            _ => {}
        }
        Ok(())
    }
}

impl Record for permissions::User {
    fn set(&mut self, field: u64, v: Field<'_>) -> Result<()> {
        match field {
            1 => self.name = v.bytes()?.to_vec(),
            2 => self.password = v.bytes()?.to_vec(),
            3 => self
                .roles
                .push(std::str::from_utf8(v.bytes()?).map_err(|_| ())?.to_owned()),
            4 => self.options = Some(permissions::UserAddOptions::decode(v.bytes()?)?),
            _ => {}
        }
        Ok(())
    }
}

impl Record for permissions::Role {
    fn set(&mut self, field: u64, v: Field<'_>) -> Result<()> {
        match field {
            1 => self.name = v.bytes()?.to_vec(),
            2 => self
                .key_permission
                .push(permissions::Permission::decode(v.bytes()?)?),
            _ => {}
        }
        Ok(())
    }
}

impl Record for permissions::Permission {
    fn set(&mut self, field: u64, v: Field<'_>) -> Result<()> {
        match field {
            1 => self.perm_type = i32::try_from(v.int()?).map_err(|_| ())?,
            2 => self.key = v.bytes()?.to_vec(),
            3 => self.range_end = v.bytes()?.to_vec(),
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_records_fail() {
        for bytes in [&[10, 3, 1][..], &[0], &[8, 0], &[16, 128], &[255; 11]] {
            assert!(records::KeyValue::decode(bytes).is_err())
        }
    }
}
