use std::fs;

use esp_idf_part::{
    AppType,
    BootloaderType,
    DataType,
    Error,
    Flags,
    FlashLayout,
    Partition,
    PartitionTable,
    PartitionTableType,
    SubType,
    Type,
};

const FACTORY: &str = "factory, app, factory, 0x10000, 1M\n";

fn layout() -> FlashLayout {
    FlashLayout::default()
}

fn parse_csv(csv: &str) -> Result<PartitionTable, Error> {
    PartitionTable::try_from_str(csv, &layout())
}

fn csv_line_error(csv: &str) -> (usize, String) {
    match parse_csv(csv) {
        Err(Error::Csv { line, message }) => (line, message),
        result => panic!("expected `Err(Error::Csv {{ .. }})`, found `{result:?}`"),
    }
}

/// Build a binary entry, like `gen_esp32part.py`
fn entry(ty: u8, subtype: u8, offset: u32, size: u32, name: &[u8], flags: u32) -> Vec<u8> {
    let mut entry = vec![0xAA, 0x50, ty, subtype];
    entry.extend(offset.to_le_bytes());
    entry.extend(size.to_le_bytes());
    let mut padded_name = [0; 16];
    padded_name[..name.len()].copy_from_slice(name);
    entry.extend(padded_name);
    entry.extend(flags.to_le_bytes());

    entry
}

/// Build a binary table without an MD5 entry
fn bin_table(entries: &[Vec<u8>]) -> Vec<u8> {
    let mut bin = entries.concat();
    bin.extend([0xFF; 32]);

    bin
}

fn factory_entry() -> Vec<u8> {
    entry(0x00, 0x00, 0x10000, 0x100000, b"factory", 0)
}

#[test]
fn test_parse_bin() {
    let bin = fs::read("tests/data/single_factory_no_ota.bin").unwrap();
    let table = PartitionTable::try_from(bin, &layout()).unwrap();
    let partitions = table.partitions();

    assert_eq!(partitions.len(), 3);
    assert_eq!(partitions[0].name(), "nvs");
    assert_eq!(partitions[1].name(), "phy_init");
    assert_eq!(partitions[2].name(), "factory");

    let bin = fs::read("tests/data/factory_app_two_ota.bin").unwrap();
    let table = PartitionTable::try_from(bin, &layout()).unwrap();
    let partitions = table.partitions();

    assert_eq!(partitions.len(), 6);
    assert_eq!(partitions[3].name(), "factory");
    assert_eq!(partitions[3].ty(), Type::App);
    assert_eq!(partitions[3].subtype(), SubType::App(AppType::Factory));
    assert_eq!(partitions[3].offset(), 0x10000);
    assert_eq!(partitions[3].size(), 0x100000);
    assert_eq!(partitions[3].flags(), Flags::empty());
}

#[test]
fn test_parse_csv() {
    let csv = fs::read_to_string("tests/data/single_factory_no_ota.csv").unwrap();
    let table = PartitionTable::try_from(csv, &layout()).unwrap();
    let partitions = table.partitions();

    assert_eq!(partitions.len(), 3);
    assert_eq!(partitions[0].name(), "nvs");
    assert_eq!(partitions[1].name(), "phy_init");
    assert_eq!(partitions[2].name(), "factory");

    let csv = fs::read("tests/data/factory_app_two_ota.csv").unwrap();
    let table = PartitionTable::try_from(csv, &layout()).unwrap();
    let partitions = table.partitions();

    assert_eq!(partitions.len(), 6);
    assert_eq!(partitions[3].name(), "factory");
    assert_eq!(partitions[3].ty(), Type::App);
    assert_eq!(partitions[3].subtype(), SubType::App(AppType::Factory));
    assert_eq!(partitions[3].offset(), 0x10000);
    assert_eq!(partitions[3].size(), 0x100000);
    assert_eq!(partitions[3].flags(), Flags::empty());
}

#[test]
fn test_conversion_between_types() {
    let csv = fs::read_to_string("tests/data/single_factory_no_ota.csv").unwrap();
    let table_a = PartitionTable::try_from(csv, &layout()).unwrap();
    let bin = table_a.to_bin().unwrap();
    let table_b = PartitionTable::try_from(bin, &layout()).unwrap();

    assert_eq!(table_a, table_b);

    let bin = fs::read("tests/data/factory_app_two_ota.bin").unwrap();
    let table_a = PartitionTable::try_from(bin, &layout()).unwrap();
    let csv = table_a.to_csv();
    let table_b = PartitionTable::try_from(csv, &layout()).unwrap();

    assert_eq!(table_a, table_b);
}

/// The binary was generated with `gen_esp32part.py --primary-bootloader-offset
/// 0x0` of ESP-IDF v6.0 from the CSV
#[test]
fn test_bootloader_partition_table_and_tee_partitions() {
    let mut layout = FlashLayout::default();
    layout.primary_bootloader_offset = Some(0x0);
    let bin = fs::read("tests/data/esp_tee_bootloader_ota.bin").unwrap();
    let csv = fs::read_to_string("tests/data/esp_tee_bootloader_ota.csv").unwrap();

    let from_bin = PartitionTable::try_from_bytes(&bin, &layout).unwrap();
    let from_csv = PartitionTable::try_from_str(&csv, &layout).unwrap();
    assert_eq!(from_csv, from_bin);
    assert_eq!(from_csv.to_bin().unwrap(), bin);

    let subtype = |name| from_bin.find(name).unwrap().subtype();
    assert_eq!(subtype("bootloader"), BootloaderType::Primary.into());
    assert_eq!(
        subtype("partition_table"),
        PartitionTableType::Primary.into()
    );
    assert_eq!(subtype("tee_0"), AppType::Tee_0.into());
    assert_eq!(subtype("tee_otadata"), DataType::TeeOta.into());
    assert_eq!(subtype("bootloader_ota"), BootloaderType::Ota.into());
    assert_eq!(subtype("pt_ota"), PartitionTableType::Ota.into());
    assert_eq!(subtype("storage"), DataType::Undefined.into());
    assert_eq!(subtype("custom"), SubType::Custom(0x01));

    let bootloader = from_bin.find("bootloader").unwrap();
    assert_eq!((bootloader.offset(), bootloader.size()), (0x0, 0x8000));
    let table = from_bin.find("partition_table").unwrap();
    assert_eq!((table.offset(), table.size()), (0x8000, 0x1000));
    let bootloader_ota = from_bin.find("bootloader_ota").unwrap();
    assert_eq!(bootloader_ota.size(), 0x8000);

    // The CSV round-trips
    assert_eq!(
        PartitionTable::try_from_str(from_csv.to_csv(), &layout).unwrap(),
        from_csv
    );
}

#[test]
fn test_bootloader_partitions_require_bootloader_offsets() {
    let (line, message) = csv_line_error(&format!(
        "bootloader, bootloader, primary, N/A, N/A\n{FACTORY}"
    ));
    assert_eq!(line, 1);
    assert!(message.contains("primary bootloader offset"), "{message}");

    let mut layout = FlashLayout::default();
    layout.primary_bootloader_offset = Some(0x1000);
    let csv = format!("{FACTORY}recovery, bootloader, recovery, N/A, N/A\n");
    match PartitionTable::try_from_str(csv, &layout) {
        Err(Error::Csv { message, .. }) => {
            assert!(message.contains("recovery bootloader offset"), "{message}")
        }
        result => panic!("expected `Err(Error::Csv {{ .. }})`, found `{result:?}`"),
    }
}

#[test]
fn test_partition_table_offset_places_partitions() {
    let mut layout = FlashLayout::default();
    layout.partition_table_offset = 0x10000;
    let csv = "nvs, data, nvs, , 0x6000\nfactory, app, factory, , 1M\n";
    let table = PartitionTable::try_from_str(csv, &layout).unwrap();

    assert_eq!(table.find("nvs").unwrap().offset(), 0x11000);
    assert_eq!(table.find("factory").unwrap().offset(), 0x20000);
}

#[test]
fn test_unknown_subtypes_are_custom() {
    let bin = bin_table(&[
        factory_entry(),
        entry(0x00, 0x40, 0x110000, 0x10000, b"app_custom", 0),
        entry(0x01, 0x40, 0x9000, 0x1000, b"data_custom", 0),
    ]);
    let table = PartitionTable::try_from_bytes(bin, &layout()).unwrap();
    assert_eq!(table.partitions()[1].subtype(), SubType::Custom(0x40));
    assert_eq!(table.partitions()[2].subtype(), SubType::Custom(0x40));

    let table = parse_csv(&format!("{FACTORY}x, data, 0x40, 0x9000, 0x1000\n")).unwrap();
    assert_eq!(table.find("x").unwrap().subtype(), SubType::Custom(0x40));
}

#[test]
fn test_subtype_names_must_belong_to_the_type() {
    for line in [
        "x, app, ota, 0x110000, 1M",
        "x, app, nvs, 0x110000, 1M",
        "x, data, factory, 0x9000, 0x2000",
        "x, data, test, 0x9000, 0x1000",
        "x, 0x40, nvs, 0x9000, 0x1000",
    ] {
        let (line_number, message) = csv_line_error(&format!("{FACTORY}{line}\n"));
        assert_eq!(line_number, 2);
        assert!(message.contains("invalid subtype"), "{message}");
    }
}

#[test]
fn test_subtype_must_belong_to_the_type() -> Result<(), String> {
    let table = PartitionTable::new(vec![Partition::new(
        "factory",
        Type::App,
        SubType::Data(DataType::Nvs),
        0x10000,
        0x10000,
        Flags::empty(),
    )]);

    match table.validate(&layout()) {
        Err(Error::InvalidSubtype(name)) if name == "factory" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::InvalidSubtype(_))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_custom_subtypes_are_named_when_known() {
    let partition = Partition::new(
        "ota_0",
        Type::App,
        SubType::Custom(0x10),
        0x10000,
        0x10000,
        Flags::empty(),
    );

    assert_eq!(partition.subtype(), SubType::App(AppType::Ota_0));
}

#[test]
fn test_custom_types_are_named_when_known() {
    let partition = Partition::new(
        "factory",
        Type::Custom(0x00),
        SubType::Custom(0x00),
        0x10000,
        0x10000,
        Flags::empty(),
    );

    assert_eq!(partition.ty(), Type::App);
    assert_eq!(partition.subtype(), SubType::App(AppType::Factory));
}

#[test]
fn test_deserialized_partitions_are_named_when_known() -> Result<(), String> {
    let factory = r#"{"name":"factory","ty":"app","subtype":{"app":"factory"},"offset":65536,"size":65536,"flags":""}"#;
    let custom = r#"{"name":"factory2","ty":{"custom":0},"subtype":{"custom":0},"offset":131072,"size":65536,"flags":""}"#;
    let json = format!(r#"{{"partitions":[{factory},{custom}]}}"#);
    let table: PartitionTable = serde_json::from_str(&json).unwrap();

    let partition = table.find("factory2").unwrap();
    assert_eq!(partition.ty(), Type::App);
    assert_eq!(partition.subtype(), SubType::App(AppType::Factory));

    match table.validate(&layout()) {
        Err(Error::MultiplePartitions(SubType::App(AppType::Factory))) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::MultiplePartitions(_))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_negative_numbers_are_rejected() {
    for line in [
        "x, data, nvs, -0x1000, 0x1000",
        "x, data, nvs, 0x9000, -4K",
        "x, -1, nvs, 0x9000, 0x1000",
        "x, data, -1, 0x9000, 0x1000",
    ] {
        let (line_number, _) = csv_line_error(&format!("{FACTORY}{line}\n"));
        assert_eq!(line_number, 2, "{line}");
    }
}

#[test]
fn test_unknown_flags_are_kept() {
    let bin = bin_table(&[entry(0x00, 0x00, 0x10000, 0x100000, b"factory", 0b101)]);
    let table = PartitionTable::try_from_bytes(bin, &layout()).unwrap();

    assert_eq!(table.partitions()[0].flags().bits(), 0b101);
    assert!(table.partitions()[0].flags().contains(Flags::ENCRYPTED));
}

#[test]
fn test_names_stop_at_the_first_nul() {
    let bin = bin_table(&[entry(0x00, 0x00, 0x10000, 0x100000, b"fac\0junk", 0)]);
    let table = PartitionTable::try_from_bytes(bin, &layout()).unwrap();

    assert_eq!(table.partitions()[0].name(), "fac");
}

#[test]
fn test_long_csv_names_are_truncated() {
    let table = parse_csv("areallylongpartitionname, app, factory, 0x10000, 1M\n").unwrap();

    assert_eq!(table.partitions()[0].name(), "areallylongparti");
}

#[test]
fn test_long_names_are_an_error() -> Result<(), String> {
    let table = PartitionTable::new(vec![Partition::new(
        "areallylongpartitionname",
        Type::App,
        SubType::App(AppType::Factory),
        0x10000,
        0x10000,
        Flags::empty(),
    )]);

    match table.validate(&layout()) {
        Err(Error::NameTooLong(_)) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::NameTooLong(_))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_csv_syntax_follows_esp_idf() {
    let csv = format!(
        "\u{feff}  # indented comment\n   \n{FACTORY}nvs, DATA, NVS, , 0x10K\nstorage, data, , , 64K\n"
    );
    let table = parse_csv(&csv).unwrap();

    let nvs = table.find("nvs").unwrap();
    assert_eq!(nvs.subtype(), SubType::Data(DataType::Nvs));
    assert_eq!(nvs.size(), 0x4000);
    assert_eq!(
        table.find("storage").unwrap().subtype(),
        SubType::Data(DataType::Undefined)
    );
}

#[test]
fn test_every_named_subtype_round_trips_through_csv() {
    let partitions = vec![
        Partition::new(
            "factory",
            Type::App,
            AppType::Factory.into(),
            0x10000,
            0x10000,
            Flags::empty(),
        ),
        Partition::new(
            "ota_15",
            Type::App,
            AppType::Ota_15.into(),
            0x20000,
            0x10000,
            Flags::empty(),
        ),
        Partition::new(
            "tee_1",
            Type::App,
            AppType::Tee_1.into(),
            0x30000,
            0x10000,
            Flags::empty(),
        ),
        Partition::new(
            "nvs_keys",
            Type::Data,
            DataType::NvsKeys.into(),
            0x9000,
            0x1000,
            Flags::ENCRYPTED,
        ),
        Partition::new(
            "efuse",
            Type::Data,
            DataType::EfuseEm.into(),
            0xa000,
            0x1000,
            Flags::empty(),
        ),
        Partition::new(
            "tee_ota",
            Type::Data,
            DataType::TeeOta.into(),
            0xb000,
            0x2000,
            Flags::empty(),
        ),
        Partition::new(
            "nvs",
            Type::Data,
            DataType::Nvs.into(),
            0xd000,
            0x1000,
            Flags::READONLY,
        ),
        Partition::new(
            "pt_ota",
            Type::PartitionTable,
            PartitionTableType::Ota.into(),
            0xe000,
            0x1000,
            Flags::empty(),
        ),
    ];
    let table = PartitionTable::new(partitions);
    table.validate(&layout()).unwrap();

    assert_eq!(parse_csv(&table.to_csv()).unwrap(), table);
}

#[test]
fn test_esp_idf_unit_test_partition_tables() {
    let files = vec![
        "tests/data/partition_table_unit_test_app_2m.csv",
        "tests/data/partition_table_unit_test_app.csv",
        "tests/data/partition_table_unit_test_two_ota_2m.csv",
        "tests/data/partition_table_unit_test_two_ota.csv",
    ];

    for file in files {
        let csv = fs::read_to_string(file).expect("Unable to read partition table file");
        let table = PartitionTable::try_from(csv, &layout()).unwrap();

        let factory = table.find("factory").unwrap();
        assert_eq!(factory.ty(), Type::App);
        assert_eq!(factory.subtype(), SubType::App(AppType::Factory));
    }
}

#[test]
fn test_circuitpython_partition_tables() {
    let files = vec![
        "tests/data/partitions-16MB-no-uf2.csv",
        "tests/data/partitions-16MB.csv",
        "tests/data/partitions-2MB-no-uf2.csv",
        "tests/data/partitions-4MB-no-uf2.csv",
        "tests/data/partitions-4MB.csv",
        "tests/data/partitions-8MB-no-uf2.csv",
        "tests/data/partitions-8MB.csv",
    ];

    for file in files {
        let csv = fs::read_to_string(file).unwrap();
        PartitionTable::try_from(csv, &layout()).unwrap();
    }
}

#[test]
fn test_large_data_partition() {
    let csv = fs::read_to_string("tests/data/large_data_partition.csv").unwrap();
    let table = PartitionTable::try_from(csv, &layout()).unwrap();
    let partitions = table.partitions();

    assert_eq!(partitions.len(), 4);
    assert_eq!(partitions[0].name(), "nvs");
    assert_eq!(partitions[1].name(), "phy_init");
    assert_eq!(partitions[2].name(), "factory");
    assert_eq!(partitions[3].name(), "storage");
    assert_eq!(partitions[3].size(), 29 * 1024 * 1024);
}

#[test]
fn test_error_when_no_app_partition() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_no_app_partition.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::NoAppPartition) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::NoAppPartition)`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_multiple_factory_partitions() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_multiple_factory.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::MultiplePartitions(SubType::App(AppType::Factory))) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::MultiplePartitions(factory))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_factory_partition_too_large() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_factory_too_large.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::PartitionTooLarge(name)) if name == "factory" => Ok(()),
        result => Err(format!(
            "expected `Err(PartitionTooLarge(\"factory\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_multiple_otadata_partitions() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_multiple_otadata.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::MultiplePartitions(SubType::Data(DataType::Ota))) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::MultiplePartitions(ota))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_otadata_size_invalid() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_otadata_invalid_size.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::InvalidOtadataSize(name)) if name == "otadata1" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::InvalidOtadataSize(\"otadata1\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_multiple_tee_otadata_partitions() -> Result<(), String> {
    let csv = format!("{FACTORY}a, data, tee_ota, 0x9000, 8K\nb, data, tee_ota, , 8K\n");

    match parse_csv(&csv) {
        Err(Error::MultiplePartitions(SubType::Data(DataType::TeeOta))) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::MultiplePartitions(tee_ota))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_unaligned_app_partition() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_unaligned_app_partition.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::UnalignedOffset {
            name,
            offset: 0x10010,
            alignment: 0x10000,
        }) if name == "factory" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::UnalignedOffset {{ .. }})`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_unaligned_app_size() -> Result<(), String> {
    match parse_csv("factory, app, factory, 0x10000, 0x10010\n") {
        Err(Error::UnalignedSize {
            size: 0x10010,
            alignment: 0x1000,
            ..
        }) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::UnalignedSize {{ .. }})`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_unaligned_custom_partition() -> Result<(), String> {
    let table = PartitionTable::new(vec![
        Partition::new(
            "factory",
            Type::App,
            AppType::Factory.into(),
            0x10000,
            0x10000,
            Flags::empty(),
        ),
        Partition::new(
            "custom",
            Type::Custom(0x40),
            SubType::Custom(0),
            0x20800,
            0x1000,
            Flags::empty(),
        ),
    ]);

    match table.validate(&layout()) {
        Err(Error::UnalignedOffset { name, .. }) if name == "custom" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::UnalignedOffset {{ .. }})`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_empty_offsets_are_aligned_to_sectors() {
    let csv =
        format!("{FACTORY}a, data, fat, , 0x1800\nb, data, nvs, , 0x3000\nc, 0x40, 0, , 0x1000\n");
    let table = parse_csv(&csv).unwrap();

    assert_eq!(table.find("b").unwrap().offset(), 0x112000);
    assert_eq!(table.find("c").unwrap().offset(), 0x115000);
}

#[test]
fn test_error_when_duplicate_partition_names() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_conflicting_names.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::DuplicatePartitions(name)) if &name == "ota_0" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::DuplicatePartitions(\"ota_0\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_identical_partitions() -> Result<(), String> {
    let csv = format!("{FACTORY}nvs, data, nvs, 0x9000, 0x6000\nnvs, data, nvs, 0x9000, 0x6000\n");

    match parse_csv(&csv) {
        Err(Error::DuplicatePartitions(name)) if &name == "nvs" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::DuplicatePartitions(\"nvs\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_partitions_overlapping() -> Result<(), String> {
    let csv = fs::read_to_string("tests/data/err_overlapping_partitions.csv").unwrap();

    match parse_csv(&csv) {
        Err(Error::OverlappingPartitions(a, b)) if a == "ota_0" && b == "ota_1" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::OverlappingPartitions(\"ota_0\", \"ota_1\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_partition_below_partition_table() -> Result<(), String> {
    let csv = format!("nvs, data, nvs, 0x8000, 0x6000\n{FACTORY}");

    match parse_csv(&csv) {
        Err(Error::PartitionBelowPartitionTable {
            name,
            offset: 0x8000,
            table_end: 0x9000,
        }) if name == "nvs" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::PartitionBelowPartitionTable {{ .. }})`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_readonly_otadata() -> Result<(), String> {
    let csv = format!("{FACTORY}otadata, data, ota, 0x9000, 0x2000, readonly\n");

    match parse_csv(&csv) {
        Err(Error::ReadOnlyNotAllowed(name)) if name == "otadata" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::ReadOnlyNotAllowed(\"otadata\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_read_write_nvs_too_small() -> Result<(), String> {
    parse_csv(&format!(
        "{FACTORY}nvs, data, nvs, 0x9000, 0x1000, readonly\n"
    ))
    .unwrap();

    match parse_csv(&format!("{FACTORY}nvs, data, nvs, 0x9000, 0x1000\n")) {
        Err(Error::NvsPartitionTooSmall(name)) if name == "nvs" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::NvsPartitionTooSmall(\"nvs\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_type_is_0xff() -> Result<(), String> {
    match parse_csv(&format!("{FACTORY}x, 0xff, 0, 0x9000, 0x1000\n")) {
        Err(Error::InvalidType(name)) if name == "x" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::InvalidType(\"x\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_error_when_values_overflow() {
    let (line, _) = csv_line_error(&format!("{FACTORY}nvs, data, nvs, 0x9000, 5000M\n"));
    assert_eq!(line, 2);

    let (line, _) = csv_line_error(&format!("{FACTORY}nvs, data, nvs, 0xFFFFF000, 0x2000\n"));
    assert_eq!(line, 2);

    let table = PartitionTable::new(vec![
        Partition::new(
            "factory",
            Type::App,
            AppType::Factory.into(),
            0x10000,
            0x10000,
            Flags::empty(),
        ),
        Partition::new(
            "a",
            Type::Data,
            DataType::Fat.into(),
            0xFFFF_F000,
            0x2000,
            Flags::empty(),
        ),
        Partition::new(
            "b",
            Type::Data,
            DataType::Fat.into(),
            0xFFFF_F000,
            0x2000,
            Flags::empty(),
        ),
    ]);
    assert!(table.partitions()[1].overlaps(&table.partitions()[2]));
}

#[test]
fn test_empty_offsets_are_correctly_calculated() {
    let csv = fs::read_to_string("tests/data/partition_table_unit_test_two_ota.csv").unwrap();
    let table = PartitionTable::try_from(csv, &layout()).unwrap();

    let partitions = table.partitions();
    let first = &partitions[0];

    let mut offset = 0x9000;

    assert_eq!(first.name(), "nvs");
    assert_eq!(first.offset(), offset);
    offset += first.size();

    for next in &partitions[1..] {
        assert_eq!(next.offset(), offset);
        offset += next.size();
    }
}

#[test]
fn test_maximum_partition_size_is_enforced() -> Result<(), String> {
    let table = PartitionTable::new(vec![Partition::new(
        "factory",
        Type::App,
        SubType::App(AppType::Factory),
        0x10000,
        32 * 1024 * 1024, // 32MB, too big!
        Flags::empty(),
    )]);

    match table.validate(&layout()) {
        Err(Error::PartitionTooLarge(name)) if &name == "factory" => Ok(()),
        result => Err(format!(
            "expected `Err(Error::PartitionTooLarge(\"factory\"))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_empty_input_is_an_error() -> Result<(), String> {
    match PartitionTable::try_from(Vec::<u8>::new(), &layout()) {
        Err(Error::NoAppPartition) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::NoAppPartition)`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_one_byte_input_is_an_error() -> Result<(), String> {
    // The first byte of the binary magic is not valid UTF-8, so the input is
    // not CSV either.
    match PartitionTable::try_from(vec![0xAA], &layout()) {
        Err(Error::FromUtf8Error(_)) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::FromUtf8Error(_))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_magic_only_input_is_an_error() -> Result<(), String> {
    match PartitionTable::try_from(vec![0xAA, 0x50], &layout()) {
        Err(Error::LengthNotMultipleOf32) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::LengthNotMultipleOf32)`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_data_after_the_end_marker_is_ignored() {
    let mut bin = bin_table(&[factory_entry()]);
    bin.extend([0xFF; 5]);

    PartitionTable::try_from_bytes(bin, &layout()).unwrap();
}

#[test]
fn test_invalid_magic_is_an_error() -> Result<(), String> {
    let mut bad = factory_entry();
    bad[0] = 0x00;

    match PartitionTable::try_from_bytes(bin_table(&[factory_entry(), bad]), &layout()) {
        Err(Error::InvalidMagic(1)) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::InvalidMagic(1))`, found `{result:?}`"
        )),
    }
}

#[test]
fn test_invalid_checksum_is_an_error() -> Result<(), String> {
    let mut bin = PartitionTable::try_from_str(FACTORY, &layout())
        .unwrap()
        .to_bin()
        .unwrap();
    bin[0x30] ^= 0xFF;

    match PartitionTable::try_from_bytes(bin, &layout()) {
        Err(Error::InvalidChecksum { .. }) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::InvalidChecksum {{ .. }})`, found `{result:?}`"
        )),
    }
}

/// Make a valid partition table with `count` partitions: one `app` partition
/// and the other partitions of type `data`
fn table_with_partitions(count: usize) -> PartitionTable {
    let app = Partition::new(
        "factory",
        Type::App,
        SubType::App(AppType::Factory),
        0x100000,
        0x100000,
        Flags::empty(),
    );
    let data = (1..count).map(|index| {
        Partition::new(
            format!("data{index}"),
            Type::Data,
            SubType::Data(DataType::Fat),
            0x9000 + 0x1000 * index as u32,
            0x1000,
            Flags::empty(),
        )
    });

    PartitionTable::new(std::iter::once(app).chain(data).collect())
}

#[test]
fn test_maximum_number_of_partitions_is_converted_to_binary() {
    // 94 partitions, the entry of the MD5 checksum and the end marker fill the
    // 0xC00 bytes of the table
    let table = table_with_partitions(94);
    let bin = table.to_bin().unwrap();

    assert_eq!(bin.len(), 0xC00);
    assert_eq!(
        PartitionTable::try_from_bytes(bin, &layout()).unwrap(),
        table
    );
}

#[test]
fn test_too_many_partitions_are_not_converted_to_binary() -> Result<(), String> {
    // 95 partitions leave no room for the end marker
    match table_with_partitions(95).to_bin() {
        Err(Error::TooManyPartitions(95)) => Ok(()),
        result => Err(format!(
            "expected `Err(Error::TooManyPartitions(95))`, found `{result:?}`"
        )),
    }
}
