use crate::SubType;

/// Partition table errors
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A line of the CSV partition table is invalid
    #[error("Error at line {line} of the CSV partition table: {message}")]
    Csv { line: usize, message: String },

    /// Two or more partitions with the same name were found
    #[error("Two or more partitions with the same name ('{0}') were found")]
    DuplicatePartitions(String),

    /// An entry of the binary data does not start with the partition magic
    /// bytes
    #[error("Entry {0} of the binary partition table has invalid magic bytes")]
    InvalidMagic(usize),

    /// The checksum in the binary data does not match the computed value
    #[error(
        "The binary's checksum is invalid (expected '{expected:02x?}', computed '{computed:02x?}')"
    )]
    InvalidChecksum {
        expected: Vec<u8>,
        computed: Vec<u8>,
    },

    /// A partition of type 'data' and subtype 'ota' or 'tee_ota' does not have
    /// a size of 0x2000 (8k) bytes
    #[error("Partition '{0}' must have a size of 0x2000 (8k) bytes")]
    InvalidOtadataSize(String),

    /// A partition's subtype does not belong to its type
    #[error("Partition '{0}' has a subtype which does not belong to its type")]
    InvalidSubtype(String),

    /// A partition has type 0xFF
    #[error("Partition '{0}' has the invalid type 0xFF")]
    InvalidType(String),

    /// The length of the binary data is not a multiple of 32
    #[error("The length of the binary data is not a multiple of 32")]
    LengthNotMultipleOf32,

    /// More than one partition has a subtype which must be unique: 'factory',
    /// 'ota' or 'tee_ota'
    #[error("Multiple partitions with subtype '{0}' were found")]
    MultiplePartitions(SubType),

    /// A partition's name is longer than 16 bytes
    #[error("The name of partition '{0}' is longer than 16 bytes")]
    NameTooLong(String),

    /// No partition of type 'app' was found in the partition table
    #[error("No partition of type 'app' was found in the partition table")]
    NoAppPartition,

    /// No end marker was found in the binary data
    #[error("No end marker was found in the binary data")]
    NoEndMarker,

    /// A read/write NVS partition is smaller than 0x3000 bytes
    #[error(
        "NVS partition '{0}' must have a size of at least 0x3000 (12k) bytes or be flagged as 'readonly'"
    )]
    NvsPartitionTooSmall(String),

    /// Two partitions are overlapping each other
    #[error("Two partitions are overlapping each other: '{0}' and '{1}'")]
    OverlappingPartitions(String, String),

    /// A partition starts before the end of the partition table
    #[error(
        "Partition '{name}' at {offset:#x} starts before the end of the partition table at {table_end:#x}"
    )]
    PartitionBelowPartitionTable {
        name: String,
        offset: u32,
        table_end: u64,
    },

    /// An app partition is above the maximum supported size of 16MB
    #[error("Partition larger than maximum supported size of 16MB: '{0}'")]
    PartitionTooLarge(String),

    /// A partition has the 'readonly' flag, which its subtype does not allow
    #[error("Partition '{0}' cannot be read-only")]
    ReadOnlyNotAllowed(String),

    /// The partitions do not fit in the binary partition table
    #[error("The partition table has {0} partitions, but at most 94 fit in its binary form")]
    TooManyPartitions(usize),

    /// A partition's offset is not aligned
    #[error("Partition '{name}' has offset {offset:#x}, which is not aligned to {alignment:#x}")]
    UnalignedOffset {
        name: String,
        offset: u32,
        alignment: u32,
    },

    /// An app partition's size is not aligned
    #[error("Partition '{name}' has size {size:#x}, which is not aligned to {alignment:#x}")]
    UnalignedSize {
        name: String,
        size: u32,
        alignment: u32,
    },

    /// An error which occurred while trying to convert bytes to a String
    #[error(transparent)]
    FromUtf8Error(#[from] std::string::FromUtf8Error),
}
