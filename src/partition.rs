use serde::{Deserialize, Serialize};
use strum::{Display, EnumIter, EnumString, FromRepr, IntoEnumIterator};

use crate::Error;

pub(crate) const ENTRY_SIZE: usize = 32;
pub(crate) const MAX_NAME_LEN: usize = 16;

const MAGIC_BYTES: [u8; 2] = [0xAA, 0x50];
const APP_ALIGNMENT: u32 = 0x10000;
const OTHER_ALIGNMENT: u32 = 0x1000;
const APP_SIZE_ALIGNMENT: u32 = 0x1000;
/// The bootloader cannot load app partitions larger than 16MB, see
/// `ESP_IMAGE_MAX_FLASH_ADDR_SIZE` in ESP-IDF's `esp_image_format.c`
const MAX_APP_SIZE: u32 = 0x100_0000;
const OTADATA_SIZE: u32 = 0x2000;
const NVS_READ_WRITE_MIN_SIZE: u32 = 0x3000;

/// Flag names as written in CSV partition tables
const FLAG_NAMES: [(&str, Flags); 2] = [
    ("encrypted", Flags::ENCRYPTED),
    ("readonly", Flags::READONLY),
];

/// Partition types
///
/// Types `0x00`-`0x3F` are reserved for ESP-IDF, `0x40`-`0xFE` are available
/// for application-defined partition types. Type `0xFF` is invalid.
///
/// See the ESP-IDF documentation:
/// <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html#type-field>
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Type {
    App,
    Data,
    Bootloader,
    PartitionTable,
    Custom(u8),
}

impl core::fmt::Display for Type {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            Type::App => write!(f, "app"),
            Type::Data => write!(f, "data"),
            Type::Bootloader => write!(f, "bootloader"),
            Type::PartitionTable => write!(f, "partition_table"),
            Type::Custom(ty) => write!(f, "{ty:#04x}"),
        }
    }
}

impl From<u8> for Type {
    fn from(ty: u8) -> Self {
        match ty {
            0x00 => Type::App,
            0x01 => Type::Data,
            0x02 => Type::Bootloader,
            0x03 => Type::PartitionTable,
            ty => Type::Custom(ty),
        }
    }
}

impl From<Type> for u8 {
    fn from(ty: Type) -> Self {
        match ty {
            Type::App => 0x00,
            Type::Data => 0x01,
            Type::Bootloader => 0x02,
            Type::PartitionTable => 0x03,
            Type::Custom(ty) => ty,
        }
    }
}

impl Type {
    /// Return a `String` stating which subtypes are allowed for the given type.
    ///
    /// This is useful for error handling in dependent packages.
    pub fn subtype_hint(&self) -> String {
        let names: Vec<String> = match self {
            Type::App => AppType::iter().map(|ty| format!("'{ty}'")).collect(),
            Type::Data => DataType::iter().map(|ty| format!("'{ty}'")).collect(),
            Type::Bootloader => BootloaderType::iter().map(|ty| format!("'{ty}'")).collect(),
            Type::PartitionTable => PartitionTableType::iter()
                .map(|ty| format!("'{ty}'"))
                .collect(),
            Type::Custom(..) => return "a number from 0x00 to 0xFE".into(),
        };

        format!("{}, or a number from 0x00 to 0xFE", names.join(", "))
    }
}

/// Partition subtypes
///
/// The meaning of a subtype depends on the partition [Type]. Subtypes without
/// a name, like application-defined subtypes or subtypes added through
/// `EXTRA_PARTITION_SUBTYPES`, are represented by [`SubType::Custom`].
///
/// See the ESP-IDF documentation:
/// <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html#subtype>
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SubType {
    App(AppType),
    Data(DataType),
    Bootloader(BootloaderType),
    PartitionTable(PartitionTableType),
    Custom(u8),
}

impl core::fmt::Display for SubType {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        match self {
            SubType::App(ty) => write!(f, "{ty}"),
            SubType::Data(ty) => write!(f, "{ty}"),
            SubType::Bootloader(ty) => write!(f, "{ty}"),
            SubType::PartitionTable(ty) => write!(f, "{ty}"),
            SubType::Custom(ty) => write!(f, "{ty:#04x}"),
        }
    }
}

impl From<AppType> for SubType {
    fn from(ty: AppType) -> Self {
        SubType::App(ty)
    }
}

impl From<DataType> for SubType {
    fn from(ty: DataType) -> Self {
        SubType::Data(ty)
    }
}

impl From<BootloaderType> for SubType {
    fn from(ty: BootloaderType) -> Self {
        SubType::Bootloader(ty)
    }
}

impl From<PartitionTableType> for SubType {
    fn from(ty: PartitionTableType) -> Self {
        SubType::PartitionTable(ty)
    }
}

impl From<SubType> for u8 {
    fn from(subtype: SubType) -> Self {
        match subtype {
            SubType::App(ty) => ty as u8,
            SubType::Data(ty) => ty as u8,
            SubType::Bootloader(ty) => ty as u8,
            SubType::PartitionTable(ty) => ty as u8,
            SubType::Custom(ty) => ty,
        }
    }
}

impl SubType {
    /// Create the subtype with the given value for a partition of type `ty`
    ///
    /// Values without a name for the given type become [`SubType::Custom`].
    pub fn new(ty: Type, value: u8) -> Self {
        let named = match ty {
            Type::App => AppType::from_repr(value).map(Self::App),
            Type::Data => DataType::from_repr(value).map(Self::Data),
            Type::Bootloader => BootloaderType::from_repr(value).map(Self::Bootloader),
            Type::PartitionTable => PartitionTableType::from_repr(value).map(Self::PartitionTable),
            Type::Custom(..) => None,
        };

        named.unwrap_or(Self::Custom(value))
    }

    /// Whether this subtype can be used with partitions of type `ty`
    fn belongs_to(&self, ty: Type) -> bool {
        matches!(
            (self, ty),
            (SubType::Custom(..), _)
                | (SubType::App(..), Type::App)
                | (SubType::Data(..), Type::Data)
                | (SubType::Bootloader(..), Type::Bootloader)
                | (SubType::PartitionTable(..), Type::PartitionTable)
        )
    }
}

/// Partition subtypes which can be used with [`Type::App`] partitions
///
/// See the ESP-IDF documentation:
/// <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html#subtype>
#[allow(non_camel_case_types)]
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Deserialize,
    Serialize,
    Display,
    EnumIter,
    EnumString,
    FromRepr,
)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case", ascii_case_insensitive)]
#[non_exhaustive]
pub enum AppType {
    Factory = 0x00,
    Ota_0   = 0x10,
    Ota_1   = 0x11,
    Ota_2   = 0x12,
    Ota_3   = 0x13,
    Ota_4   = 0x14,
    Ota_5   = 0x15,
    Ota_6   = 0x16,
    Ota_7   = 0x17,
    Ota_8   = 0x18,
    Ota_9   = 0x19,
    Ota_10  = 0x1A,
    Ota_11  = 0x1B,
    Ota_12  = 0x1C,
    Ota_13  = 0x1D,
    Ota_14  = 0x1E,
    Ota_15  = 0x1F,
    Test    = 0x20,
    Tee_0   = 0x30,
    Tee_1   = 0x31,
}

/// Partition subtypes which can be used with [`Type::Data`] partitions
///
/// See the ESP-IDF documentation:
/// <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html#subtype>
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Deserialize,
    Serialize,
    Display,
    EnumIter,
    EnumString,
    FromRepr,
)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case", ascii_case_insensitive)]
#[non_exhaustive]
pub enum DataType {
    Ota       = 0x00,
    Phy       = 0x01,
    Nvs       = 0x02,
    Coredump  = 0x03,
    NvsKeys   = 0x04,
    #[serde(rename = "efuse")]
    #[strum(serialize = "efuse")]
    EfuseEm   = 0x05,
    Undefined = 0x06,
    Esphttpd  = 0x80,
    Fat       = 0x81,
    Spiffs    = 0x82,
    Littlefs  = 0x83,
    TeeOta    = 0x90,
}

/// Partition subtypes which can be used with [`Type::Bootloader`] partitions
///
/// See the ESP-IDF documentation:
/// <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html#subtype>
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Deserialize,
    Serialize,
    Display,
    EnumIter,
    EnumString,
    FromRepr,
)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case", ascii_case_insensitive)]
#[non_exhaustive]
pub enum BootloaderType {
    Primary  = 0x00,
    Ota      = 0x01,
    Recovery = 0x02,
}

/// Partition subtypes which can be used with [`Type::PartitionTable`]
/// partitions
///
/// See the ESP-IDF documentation:
/// <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html#subtype>
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Deserialize,
    Serialize,
    Display,
    EnumIter,
    EnumString,
    FromRepr,
)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case", ascii_case_insensitive)]
#[non_exhaustive]
pub enum PartitionTableType {
    Primary = 0x00,
    Ota     = 0x01,
}

bitflags::bitflags! {
    /// Partition flags
    ///
    /// - If `encrypted` is set, the partition will be encrypted if [Flash
    ///   Encryption] is enabled. Partitions of type `app`, `bootloader`,
    ///   `partition_table`, and `data` partitions of subtype `ota` and
    ///   `nvs_keys` are always encrypted, regardless of this flag.
    /// - If `readonly` is set, the partition is read-only. This flag is not
    ///   allowed for `data` partitions of subtype `ota` and `coredump`.
    ///
    /// In CSV, multiple flags are separated with a colon, for example
    /// `encrypted:readonly`.
    ///
    /// See the ESP-IDF documentation:
    /// <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html#flags>
    ///
    /// [Flash Encryption]: https://docs.espressif.com/projects/esp-idf/en/latest/esp32/security/flash-encryption.html
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
    pub struct Flags: u32 {
        /// Encrypted partition
        const ENCRYPTED = 0b0001;
        /// Read-only partition
        const READONLY  = 0b0010;
    }
}

impl Flags {
    /// Parse colon-separated flag names, as written in CSV partition tables
    pub(crate) fn from_csv(field: &str) -> Result<Self, String> {
        field
            .split(':')
            .filter(|name| !name.is_empty())
            .try_fold(Flags::empty(), |flags, name| {
                FLAG_NAMES
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, flag)| flags | *flag)
                    .ok_or_else(|| format!("unknown flag '{name}'"))
            })
    }

    fn to_csv(self) -> String {
        FLAG_NAMES
            .iter()
            .filter(|(_, flag)| self.contains(*flag))
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(":")
    }
}

/// A single partition definition
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(from = "PartitionFields")]
pub struct Partition {
    name: String,
    ty: Type,
    subtype: SubType,
    offset: u32,
    size: u32,
    flags: Flags,
}

/// The serialized fields of a [Partition], deserialized through
/// [`Partition::new`]
#[derive(Deserialize)]
struct PartitionFields {
    name: String,
    ty: Type,
    subtype: SubType,
    offset: u32,
    size: u32,
    flags: Flags,
}

impl From<PartitionFields> for Partition {
    fn from(fields: PartitionFields) -> Self {
        let PartitionFields {
            name,
            ty,
            subtype,
            offset,
            size,
            flags,
        } = fields;

        Self::new(name, ty, subtype, offset, size, flags)
    }
}

impl Partition {
    /// Construct a new partition
    ///
    /// A [`Type::Custom`] type or [`SubType::Custom`] subtype is replaced by
    /// the named one with the same value, if there is one.
    pub fn new<S>(name: S, ty: Type, subtype: SubType, offset: u32, size: u32, flags: Flags) -> Self
    where
        S: Into<String>,
    {
        let ty = Type::from(u8::from(ty));
        let subtype = match subtype {
            SubType::Custom(value) => SubType::new(ty, value),
            named => named,
        };

        Self {
            name: name.into(),
            ty,
            subtype,
            offset,
            size,
            flags,
        }
    }

    /// Return the partition's name
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Return the partition's [Type]
    pub fn ty(&self) -> Type {
        self.ty
    }

    /// Return the partition's [SubType]
    pub fn subtype(&self) -> SubType {
        self.subtype
    }

    /// Return the partition's offset
    pub fn offset(&self) -> u32 {
        self.offset
    }

    /// Return the partition's size
    pub fn size(&self) -> u32 {
        self.size
    }

    /// Return the partition's flags
    pub fn flags(&self) -> Flags {
        self.flags
    }

    /// Does this partition overlap with another?
    pub fn overlaps(&self, other: &Partition) -> bool {
        u64::from(self.offset.max(other.offset)) < self.end().min(other.end())
    }

    /// Return the partition's binary entry
    ///
    /// Names longer than 16 bytes are truncated.
    pub fn to_bin(&self) -> [u8; ENTRY_SIZE] {
        let mut entry = [0; ENTRY_SIZE];
        let name = &self.name.as_bytes()[..self.name.len().min(MAX_NAME_LEN)];

        entry[0..2].copy_from_slice(&MAGIC_BYTES);
        entry[2] = self.ty.into();
        entry[3] = self.subtype.into();
        entry[4..8].copy_from_slice(&self.offset.to_le_bytes());
        entry[8..12].copy_from_slice(&self.size.to_le_bytes());
        entry[12..12 + name.len()].copy_from_slice(name);
        entry[28..32].copy_from_slice(&self.flags.bits().to_le_bytes());

        entry
    }

    /// Return the partition's CSV record, without a line terminator
    pub fn to_csv(&self) -> String {
        format!(
            "{},{},{},{:#x},{:#x},{}",
            self.name,
            self.ty,
            self.subtype,
            self.offset,
            self.size,
            self.flags.to_csv()
        )
    }

    /// Parse the binary entry at position `index` of a partition table
    pub(crate) fn from_bin(entry: &[u8; ENTRY_SIZE], index: usize) -> Result<Self, Error> {
        if entry[0..2] != MAGIC_BYTES {
            return Err(Error::InvalidMagic(index));
        }

        // Names are NUL-padded, or exactly 16 bytes without a terminator
        let name = &entry[12..28];
        let name_len = name.iter().position(|&b| b == 0).unwrap_or(MAX_NAME_LEN);
        let name = String::from_utf8(name[..name_len].to_vec())?;

        let ty = Type::from(entry[2]);
        let word = |range: core::ops::Range<usize>| {
            u32::from_le_bytes(entry[range].try_into().expect("4-byte range"))
        };

        Ok(Self {
            name,
            ty,
            subtype: SubType::new(ty, entry[3]),
            offset: word(4..8),
            size: word(8..12),
            // Keep unknown flags, so a table round-trips unchanged
            flags: Flags::from_bits_retain(word(28..32)),
        })
    }

    pub(crate) fn alignment(ty: Type) -> u32 {
        match ty {
            Type::App => APP_ALIGNMENT,
            _ => OTHER_ALIGNMENT,
        }
    }

    /// Whether this is the primary bootloader or partition table, which are
    /// placed before the end of the partition table
    pub(crate) fn is_primary(&self) -> bool {
        matches!(
            self.subtype,
            SubType::Bootloader(BootloaderType::Primary)
                | SubType::PartitionTable(PartitionTableType::Primary)
        )
    }

    pub(crate) fn end(&self) -> u64 {
        u64::from(self.offset) + u64::from(self.size)
    }

    /// Validate the constraints which apply to a single partition
    pub(crate) fn validate(&self) -> Result<(), Error> {
        let name = || self.name.clone();

        if self.name.len() > MAX_NAME_LEN {
            return Err(Error::NameTooLong(name()));
        }

        if u8::from(self.ty) == 0xFF {
            return Err(Error::InvalidType(name()));
        }

        if !self.subtype.belongs_to(self.ty) {
            return Err(Error::InvalidSubtype(name()));
        }

        let alignment = Self::alignment(self.ty);
        if self.offset % alignment != 0 {
            return Err(Error::UnalignedOffset {
                name: name(),
                offset: self.offset,
                alignment,
            });
        }

        if self.ty == Type::App && self.size % APP_SIZE_ALIGNMENT != 0 {
            return Err(Error::UnalignedSize {
                name: name(),
                size: self.size,
                alignment: APP_SIZE_ALIGNMENT,
            });
        }

        if self.ty == Type::App && self.size > MAX_APP_SIZE {
            return Err(Error::PartitionTooLarge(name()));
        }

        let readonly = self.flags.contains(Flags::READONLY);
        match self.subtype {
            SubType::Data(DataType::Ota | DataType::Coredump) if readonly => {
                Err(Error::ReadOnlyNotAllowed(name()))
            }
            SubType::Data(DataType::Ota | DataType::TeeOta) if self.size != OTADATA_SIZE => {
                Err(Error::InvalidOtadataSize(name()))
            }
            SubType::Data(DataType::Nvs) if !readonly && self.size < NVS_READ_WRITE_MIN_SIZE => {
                Err(Error::NvsPartitionTooSmall(name()))
            }
            _ => Ok(()),
        }
    }
}
