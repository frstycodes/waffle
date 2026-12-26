// The protobuf wire format, just enough for settings-proto: varints, fixed64 and length-delimited fields.
pub enum Value<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32,
}

// `raw` is the whole field, key included, so an unknown one can be written back as it came.
pub struct Field<'a> {
    pub number: u64,
    pub value: Value<'a>,
    pub raw: &'a [u8],
}

pub fn fields(mut buf: &[u8]) -> Option<Vec<Field<'_>>> {
    let mut out = Vec::new();
    while !buf.is_empty() {
        let start = buf;
        let key = varint(&mut buf)?;
        let value = match key & 7 {
            0 => Value::Varint(varint(&mut buf)?),
            1 => Value::Fixed64(u64::from_le_bytes(take(&mut buf, 8)?.try_into().ok()?)),
            2 => {
                let len = usize::try_from(varint(&mut buf)?).ok()?;
                Value::Bytes(take(&mut buf, len)?)
            }
            5 => {
                take(&mut buf, 4)?;
                Value::Fixed32
            }
            _ => return None,
        };
        out.push(Field { number: key >> 3, value, raw: &start[..start.len() - buf.len()] });
    }
    Some(out)
}

// A google.protobuf wrapper's value (BoolValue, Int32Value): field 1, absent meaning zero.
pub fn wrapped(buf: &[u8]) -> Option<u64> {
    let value = fields(buf)?.into_iter().find_map(|f| match (f.number, f.value) {
        (1, Value::Varint(v)) => Some(v),
        _ => None,
    });
    Some(value.unwrap_or(0))
}

pub fn wrap(value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    if value != 0 {
        put_uint(&mut out, 1, value);
    }
    out
}

fn varint(buf: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = buf.split_first()?;
        *buf = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn take<'a>(buf: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    if buf.len() < len {
        return None;
    }
    let (head, rest) = buf.split_at(len);
    *buf = rest;
    Some(head)
}

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn put_key(out: &mut Vec<u8>, number: u64, wire_type: u64) {
    put_varint(out, (number << 3) | wire_type);
}

pub fn put_uint(out: &mut Vec<u8>, number: u64, value: u64) {
    put_key(out, number, 0);
    put_varint(out, value);
}

pub fn put_fixed64(out: &mut Vec<u8>, number: u64, value: u64) {
    put_key(out, number, 1);
    out.extend_from_slice(&value.to_le_bytes());
}

pub fn put_bytes(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    put_key(out, number, 2);
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}
