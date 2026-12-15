//! A library for parsing and generating ESP-IDF partition tables, both in the
//! binary and CSV formats, following the `gen_esp32part.py` tool of ESP-IDF.
//!
//! For additional information regarding the partition table format please refer
//! to the ESP-IDF documentation:
//! <https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html>
//!
//! ## Examples
//!
//! ```rust
//! use esp_idf_part::{AppType, DataType, FlashLayout, PartitionTable, SubType, Type};
//!
//! let csv = "
//! ## Name,   Type, SubType, Offset,  Size, Flags
//! nvs,      data, nvs,     ,        0x6000,
//! phy_init, data, phy,     ,        0x1000,
//! factory,  app,  factory, ,        1M,
//! ";
//!
//! // Partitions without an offset are placed after the partition table, which
//! // is at 0x8000 by default
//! let layout = FlashLayout::default();
//! let table = PartitionTable::try_from_str(csv, &layout)?;
//!
//! // Find a partition by name, type, or subtype
//! let nvs = table.find("nvs").unwrap();
//! assert_eq!(nvs.offset(), 0x9000);
//! let factory = table.find_by_type(Type::App).unwrap();
//! assert_eq!(factory.offset(), 0x10000);
//! let phy = table
//!     .find_by_subtype(Type::Data, SubType::Data(DataType::Phy))
//!     .unwrap();
//! assert_eq!(phy.name(), "phy_init");
//!
//! // Convert to the binary format, and back. `PartitionTable::try_from` accepts
//! // both formats.
//! let bin = table.to_bin()?;
//! assert_eq!(PartitionTable::try_from(bin, &layout)?, table);
//! # Ok::<(), esp_idf_part::Error>(())
//! ```

use md5::{Digest, Md5};

use self::partition::ENTRY_SIZE;
pub use self::{
    error::Error,
    partition::{
        AppType,
        BootloaderType,
        DataType,
        Flags,
        Partition,
        PartitionTableType,
        SubType,
        Type,
    },
};

mod csv;
mod error;
mod partition;

/// Size of the flash sector which holds the partition table
const PARTITION_TABLE_SIZE: u32 = 0x1000;
/// Size of the binary partition table: the partition entries, the MD5 entry,
/// and the end marker
const MAX_PARTITION_TABLE_LEN: usize = 0xC00;
/// The partition entries and the MD5 entry must leave room for the end marker
const MAX_PARTITIONS: usize = MAX_PARTITION_TABLE_LEN / ENTRY_SIZE - 2;
/// The bootloader and `gen_esp32part.py` only check the first two bytes
const MD5_MAGIC_BYTES: [u8; 2] = [0xEB, 0xEB];
const MD5_ENTRY_PREFIX: [u8; 16] = [
    0xEB, 0xEB, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
];
const END_MARKER: [u8; ENTRY_SIZE] = [0xFF; ENTRY_SIZE];

/// The placement of the bootloader and the partition table in flash
///
/// These are the `--offset`, `--primary-bootloader-offset` and
/// `--recovery-bootloader-offset` arguments of `gen_esp32part.py`.
///
/// Start from [`FlashLayout::default`] and set the fields you need:
///
/// ```rust
/// let mut layout = esp_idf_part::FlashLayout::default();
/// layout.primary_bootloader_offset = Some(0x0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct FlashLayout {
    /// Offset of the partition table (`CONFIG_PARTITION_TABLE_OFFSET`)
    ///
    /// CSV partitions without an offset start after the partition table, and
    /// all partitions other than the primary bootloader and partition table
    /// must start after it.
    pub partition_table_offset: u32,
    /// Offset of the primary bootloader, which depends on the chip
    ///
    /// Required by CSV partitions of type `bootloader`.
    pub primary_bootloader_offset: Option<u32>,
    /// Offset of the recovery bootloader
    ///
    /// Required by CSV partitions of type `bootloader` and subtype `recovery`.
    pub recovery_bootloader_offset: Option<u32>,
}

impl Default for FlashLayout {
    /// The partition table at 0x8000, the ESP-IDF default, without bootloader
    /// offsets
    fn default() -> Self {
        Self {
            partition_table_offset: 0x8000,
            primary_bootloader_offset: None,
            recovery_bootloader_offset: None,
        }
    }
}

/// A partition table; a collection of partitions
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PartitionTable {
    partitions: Vec<Partition>,
}

impl PartitionTable {
    /// Construct a new partition table from zero or more partitions
    ///
    /// The partitions are not validated, see [`PartitionTable::validate`].
    pub fn new(partitions: Vec<Partition>) -> Self {
        Self { partitions }
    }

    /// Parse and validate either a binary or a CSV partition table
    ///
    /// Binary partition tables start with the `0xAA 0x50` magic bytes.
    pub fn try_from(data: impl AsRef<[u8]>, layout: &FlashLayout) -> Result<Self, Error> {
        let data = data.as_ref();

        if data.starts_with(&[0xAA, 0x50]) {
            Self::try_from_bytes(data, layout)
        } else {
            Self::try_from_str(String::from_utf8(data.to_vec())?, layout)
        }
    }

    /// Parse and validate a binary partition table
    ///
    /// The data after the end marker is ignored.
    pub fn try_from_bytes(bytes: impl AsRef<[u8]>, layout: &FlashLayout) -> Result<Self, Error> {
        let mut md5 = Md5::new();
        let mut partitions = Vec::new();

        for (index, entry) in bytes.as_ref().chunks(ENTRY_SIZE).enumerate() {
            let entry: &[u8; ENTRY_SIZE] =
                entry.try_into().map_err(|_| Error::LengthNotMultipleOf32)?;

            if *entry == END_MARKER {
                let table = Self::new(partitions);
                table.validate(layout)?;

                return Ok(table);
            }

            if entry.starts_with(&MD5_MAGIC_BYTES) {
                // The MD5 checksum of the previous entries is in the last 16
                // bytes
                let computed = md5.clone().finalize();
                if computed[..] != entry[16..] {
                    return Err(Error::InvalidChecksum {
                        expected: entry[16..].to_vec(),
                        computed: computed.to_vec(),
                    });
                }
            } else {
                md5.update(entry);
                partitions.push(Partition::from_bin(entry, index)?);
            }
        }

        Err(Error::NoEndMarker)
    }

    /// Parse and validate a CSV partition table
    pub fn try_from_str(csv: impl AsRef<str>, layout: &FlashLayout) -> Result<Self, Error> {
        let table = Self::new(csv::parse(csv.as_ref(), layout)?);
        table.validate(layout)?;

        Ok(table)
    }

    /// Return the partitions of the partition table
    pub fn partitions(&self) -> &[Partition] {
        &self.partitions
    }

    /// Find a partition with the given name in the partition table
    pub fn find(&self, name: &str) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.name() == name)
    }

    /// Find a partition with the given type in the partition table
    pub fn find_by_type(&self, ty: Type) -> Option<&Partition> {
        self.partitions.iter().find(|p| p.ty() == ty)
    }

    /// Find a partition with the given type and subtype in the partition table
    pub fn find_by_subtype(&self, ty: Type, subtype: SubType) -> Option<&Partition> {
        self.partitions
            .iter()
            .find(|p| p.ty() == ty && p.subtype() == subtype)
    }

    /// Convert a partition table to binary
    ///
    /// Returns an error if the table has more than 94 partitions: the
    /// partitions, the MD5 checksum entry and the end marker must fit in the
    /// 0xC00 bytes of the binary table.
    pub fn to_bin(&self) -> Result<Vec<u8>, Error> {
        if self.partitions.len() > MAX_PARTITIONS {
            return Err(Error::TooManyPartitions(self.partitions.len()));
        }

        let mut bin: Vec<u8> = self.partitions.iter().flat_map(Partition::to_bin).collect();
        let md5 = Md5::digest(&bin);

        bin.extend(MD5_ENTRY_PREFIX);
        bin.extend(md5);
        bin.resize(MAX_PARTITION_TABLE_LEN, 0xFF);

        Ok(bin)
    }

    /// Convert a partition table to a CSV string
    pub fn to_csv(&self) -> String {
        let mut csv =
            String::from("# ESP-IDF Partition Table\n# Name,Type,SubType,Offset,Size,Flags\n");

        for partition in &self.partitions {
            csv.push_str(&partition.to_csv());
            csv.push('\n');
        }

        csv
    }

    /// Validate a partition table, following `gen_esp32part.py` of ESP-IDF
    ///
    /// Additionally, the table must have at least one partition of type
    /// [`Type::App`].
    pub fn validate(&self, layout: &FlashLayout) -> Result<(), Error> {
        if self.find_by_type(Type::App).is_none() {
            return Err(Error::NoAppPartition);
        }

        for partition in &self.partitions {
            partition.validate()?;
        }

        for (index, a) in self.partitions.iter().enumerate() {
            if self.partitions[index + 1..]
                .iter()
                .any(|b| a.name() == b.name())
            {
                return Err(Error::DuplicatePartitions(a.name().to_string()));
            }
        }

        let unique_subtypes = [
            SubType::App(AppType::Factory),
            SubType::Data(DataType::Ota),
            SubType::Data(DataType::TeeOta),
        ];
        for subtype in unique_subtypes {
            if self
                .partitions
                .iter()
                .filter(|p| p.subtype() == subtype)
                .count()
                > 1
            {
                return Err(Error::MultiplePartitions(subtype));
            }
        }

        let table_end = u64::from(layout.partition_table_offset) + u64::from(PARTITION_TABLE_SIZE);
        if let Some(partition) = self
            .partitions
            .iter()
            .find(|p| u64::from(p.offset()) < table_end && !p.is_primary())
        {
            return Err(Error::PartitionBelowPartitionTable {
                name: partition.name().to_string(),
                offset: partition.offset(),
                table_end,
            });
        }

        // With partitions sorted by offset, any overlap includes two
        // neighbours
        let mut sorted: Vec<&Partition> = self.partitions.iter().collect();
        sorted.sort_by_key(|p| p.offset());
        for pair in sorted.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if u64::from(b.offset()) < a.end() {
                return Err(Error::OverlappingPartitions(
                    a.name().to_string(),
                    b.name().to_string(),
                ));
            }
        }

        Ok(())
    }
}
