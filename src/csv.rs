//! Parsing of CSV partition tables, following `gen_esp32part.py` of ESP-IDF

use std::str::FromStr;

use crate::{
    AppType,
    BootloaderType,
    DataType,
    Error,
    Flags,
    FlashLayout,
    PARTITION_TABLE_SIZE,
    Partition,
    PartitionTableType,
    SubType,
    Type,
    partition::MAX_NAME_LEN,
};

/// Parse the partitions of a CSV partition table
///
/// Partitions with an empty offset start after the previous partition, or
/// after the partition table for the first one.
pub(crate) fn parse(csv: &str, layout: &FlashLayout) -> Result<Vec<Partition>, Error> {
    let csv = csv.strip_prefix('\u{feff}').unwrap_or(csv);
    let mut next_offset = layout
        .partition_table_offset
        .checked_add(PARTITION_TABLE_SIZE);
    let mut partitions = Vec::new();

    for (index, line) in csv.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let partition = parse_line(line, layout, next_offset).map_err(|message| Error::Csv {
            line: index + 1,
            message,
        })?;

        // The primary bootloader and partition table are placed before the
        // other partitions
        if !partition.is_primary() {
            next_offset = partition.offset().checked_add(partition.size());
        }

        partitions.push(partition);
    }

    Ok(partitions)
}

fn parse_line(
    line: &str,
    layout: &FlashLayout,
    next_offset: Option<u32>,
) -> Result<Partition, String> {
    let mut fields = line.split(',').map(str::trim);
    let mut field = || fields.next().unwrap_or("");

    let name = truncate_name(field());
    let ty = parse_type(field())?;
    let subtype = parse_subtype(ty, field())?;
    let offset = field();
    let size = field();
    let flags = Flags::from_csv(field())?;

    // `gen_esp32part.py` determines these offsets and sizes, and ignores the
    // fields, which may be 'N/A'
    let offset = match subtype {
        SubType::Bootloader(BootloaderType::Primary) => Some(primary_bootloader_offset(layout)?),
        SubType::Bootloader(BootloaderType::Recovery) => Some(
            layout
                .recovery_bootloader_offset
                .ok_or("a recovery bootloader partition requires the recovery bootloader offset")?,
        ),
        SubType::PartitionTable(PartitionTableType::Primary) => Some(layout.partition_table_offset),
        _ if offset.is_empty() => None,
        _ => Some(parse_int(offset)?),
    };
    let size = match ty {
        Type::Bootloader => layout
            .partition_table_offset
            .checked_sub(primary_bootloader_offset(layout)?)
            .filter(|&size| size > 0)
            .ok_or("the primary bootloader offset must be below the partition table offset")?,
        Type::PartitionTable => PARTITION_TABLE_SIZE,
        _ if size.is_empty() => return Err("the size can't be empty".into()),
        _ => parse_int(size)?,
    };
    let offset = match offset {
        Some(offset) => offset,
        None => next_offset
            .and_then(|offset| offset.checked_next_multiple_of(Partition::alignment(ty)))
            .ok_or("the partition does not fit below 4GB")?,
    };
    if offset.checked_add(size).is_none() {
        return Err("the partition does not fit below 4GB".into());
    }

    Ok(Partition::new(name, ty, subtype, offset, size, flags))
}

fn primary_bootloader_offset(layout: &FlashLayout) -> Result<u32, String> {
    layout
        .primary_bootloader_offset
        .ok_or_else(|| "a bootloader partition requires the primary bootloader offset".into())
}

/// Names longer than 16 bytes are truncated, like in ESP-IDF
fn truncate_name(name: &str) -> &str {
    let mut len = name.len().min(MAX_NAME_LEN);
    while !name.is_char_boundary(len) {
        len -= 1;
    }

    &name[..len]
}

fn parse_type(field: &str) -> Result<Type, String> {
    if let Some(ty) = parse_number::<u8>(field) {
        return Ok(Type::from(ty));
    }

    match field.to_ascii_lowercase().as_str() {
        "app" => Ok(Type::App),
        "data" => Ok(Type::Data),
        "bootloader" => Ok(Type::Bootloader),
        "partition_table" => Ok(Type::PartitionTable),
        "" => Err("the type can't be empty".into()),
        _ => Err(format!(
            "invalid type '{field}', expected 'app', 'data', 'bootloader', 'partition_table', or a number from 0x00 to 0xFE"
        )),
    }
}

fn parse_subtype(ty: Type, field: &str) -> Result<SubType, String> {
    if field.is_empty() {
        return match ty {
            Type::App => Err("an app partition cannot have an empty subtype".into()),
            _ => Ok(SubType::new(ty, DataType::Undefined as u8)),
        };
    }

    if let Some(value) = parse_number::<u8>(field) {
        return Ok(SubType::new(ty, value));
    }

    let named = match ty {
        Type::App => AppType::from_str(field).ok().map(SubType::App),
        Type::Data => DataType::from_str(field).ok().map(SubType::Data),
        Type::Bootloader => BootloaderType::from_str(field)
            .ok()
            .map(SubType::Bootloader),
        Type::PartitionTable => PartitionTableType::from_str(field)
            .ok()
            .map(SubType::PartitionTable),
        Type::Custom(..) => None,
    };

    named.ok_or_else(|| {
        format!(
            "invalid subtype '{field}' for type '{ty}', expected {}",
            ty.subtype_hint()
        )
    })
}

/// Parse an integer which may have a 'K' or 'M' suffix (1024 and 1024 * 1024)
fn parse_int(field: &str) -> Result<u32, String> {
    let lowercase = field.to_ascii_lowercase();
    let (number, multiplier) = if let Some(number) = lowercase.strip_suffix('k') {
        (number, 1024)
    } else if let Some(number) = lowercase.strip_suffix('m') {
        (number, 1024 * 1024)
    } else {
        (lowercase.as_str(), 1)
    };

    parse_number::<u32>(number)
        .and_then(|value| value.checked_mul(multiplier))
        .ok_or_else(|| format!("invalid value '{field}'"))
}

/// Parse a decimal, hex (`0x`), octal (`0o`) or binary (`0b`) number
fn parse_number<T: TryFrom<u32>>(field: &str) -> Option<T> {
    // `parse_int` negates by multiplying with `0 - 1`, which overflows for
    // unsigned types
    if field.trim_start().starts_with('-') {
        return None;
    }

    parse_int::parse::<u32>(field)
        .ok()
        .and_then(|value| T::try_from(value).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_int() {
        assert_eq!(parse_int("16384"), Ok(16384));
        assert_eq!(parse_int("0x9000"), Ok(0x9000));
        assert_eq!(parse_int("4k"), Ok(4096));
        assert_eq!(parse_int("1M"), Ok(1024 * 1024));
        assert_eq!(parse_int("0x10K"), Ok(0x4000));
        assert!(parse_int("5000M").is_err());
        assert!(parse_int("N/A").is_err());
        assert!(parse_int("-0x1000").is_err());
        assert!(parse_int("-4k").is_err());
        assert!(parse_int("-0").is_err());
    }

    #[test]
    fn test_parse_type() {
        assert_eq!(parse_type("app"), Ok(Type::App));
        assert_eq!(parse_type("DATA"), Ok(Type::Data));
        assert_eq!(parse_type("bootloader"), Ok(Type::Bootloader));
        assert_eq!(parse_type("partition_table"), Ok(Type::PartitionTable));
        assert_eq!(parse_type("0x00"), Ok(Type::App));
        assert_eq!(parse_type("1"), Ok(Type::Data));
        assert_eq!(parse_type("0x40"), Ok(Type::Custom(0x40)));
        assert!(parse_type("").is_err());
        assert!(parse_type("0x100").is_err());
        assert!(parse_type("-1").is_err());
    }

    #[test]
    fn test_parse_subtype() {
        assert_eq!(
            parse_subtype(Type::App, "factory"),
            Ok(AppType::Factory.into())
        );
        assert_eq!(parse_subtype(Type::App, "OTA_0"), Ok(AppType::Ota_0.into()));
        assert_eq!(parse_subtype(Type::App, "0x30"), Ok(AppType::Tee_0.into()));
        assert_eq!(parse_subtype(Type::App, "0x40"), Ok(SubType::Custom(0x40)));
        assert_eq!(parse_subtype(Type::Data, "nvs"), Ok(DataType::Nvs.into()));
        assert_eq!(
            parse_subtype(Type::Data, "efuse"),
            Ok(DataType::EfuseEm.into())
        );
        assert_eq!(
            parse_subtype(Type::Data, ""),
            Ok(DataType::Undefined.into())
        );
        assert_eq!(
            parse_subtype(Type::Bootloader, "recovery"),
            Ok(BootloaderType::Recovery.into())
        );
        assert_eq!(
            parse_subtype(Type::PartitionTable, "primary"),
            Ok(PartitionTableType::Primary.into())
        );
        assert_eq!(
            parse_subtype(Type::Custom(0x40), "0x01"),
            Ok(SubType::Custom(0x01))
        );

        // Names are only valid for their own type
        assert!(parse_subtype(Type::App, "ota").is_err());
        assert!(parse_subtype(Type::App, "nvs").is_err());
        assert!(parse_subtype(Type::Data, "factory").is_err());
        assert!(parse_subtype(Type::Custom(0x40), "nvs").is_err());
        assert!(parse_subtype(Type::App, "").is_err());
        assert!(parse_subtype(Type::Data, "-1").is_err());
    }

    #[test]
    fn test_parse_flags() {
        assert_eq!(Flags::from_csv(""), Ok(Flags::empty()));
        assert_eq!(Flags::from_csv("encrypted"), Ok(Flags::ENCRYPTED));
        assert_eq!(
            Flags::from_csv("encrypted:readonly"),
            Ok(Flags::ENCRYPTED | Flags::READONLY)
        );
        assert!(Flags::from_csv("foo").is_err());
    }

    #[test]
    fn test_truncate_name() {
        assert_eq!(truncate_name("factory"), "factory");
        assert_eq!(
            truncate_name("areallylongpartitionname"),
            "areallylongparti"
        );
        // 'ä' is two bytes and would be split at byte 16
        assert_eq!(truncate_name("äreallylongpartition"), "äreallylongpart");
    }
}
