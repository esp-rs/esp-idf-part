# esp-idf-part Test Data

The following CSV files in this directory were taken from [ESP-IDF's 'unit-test-app'](https://github.com/espressif/esp-idf/tree/master/tools/unit-test-app):

- `partition_table_unit_test_app_2m.csv`
- `partition_table_unit_test_app.csv`
- `partition_table_unit_test_two_ota_2m.csv`
- `partition_table_unit_test_two_ota.csv`

The following CSV files were taken from the [ESP-IDF Partition Table API Guide](https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/partition-tables.html):

- `single_factory_no_ota.csv`
- `factory_app_two_ota.csv`

The following CSV files were taken from the [circuitpython repository](https://github.com/adafruit/circuitpython/tree/5a053f9ae54ebb1a2ab74924590877cb7d28659c/ports/espressif/esp-idf-config):

- `partitions-16MB-no-uf2.csv`
- `partitions-16MB.csv`
- `partitions-2MB-no-uf2.csv`
- `partitions-4MB-no-uf2.csv`
- `partitions-4MB.csv`
- `partitions-8MB-no-uf2.csv`
- `partitions-8MB.csv`

`esp_tee_bootloader_ota.csv` was crafted by hand, and `esp_tee_bootloader_ota.bin` was generated from it with `gen_esp32part.py --primary-bootloader-offset 0x0` of ESP-IDF v6.0.

The remaining CSV files were crafted by hand.

Any included binary files were generated using [esptool](https://github.com/espressif/esptool/tree/master/esptool) to help ensure compatibility.
