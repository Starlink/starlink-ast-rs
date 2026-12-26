// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Integration tests: Channel serialization, KeyMap and native-format round trips.
//!
//! Each module is one test file in the parent directory, built into this one
//! test program so that a change to starlink-ast relinks a few programs rather than
//! one per file.

// Test code computes expected values directly; the counted `math` wrappers
// are for the library (`crates/starlink-ast/clippy.toml`).
#![allow(clippy::disallowed_methods)]

#[path = "../common/mod.rs"]
mod common;
#[path = "../fuzz_entry/mod.rs"]
mod fuzz_entry;

#[path = "../test_assoc_keymap_oracle.rs"]
mod test_assoc_keymap_oracle;
#[path = "../test_channel.rs"]
mod test_channel;
#[path = "../test_channel_dump_oracle.rs"]
mod test_channel_dump_oracle;
#[path = "../test_channel_read_oracle.rs"]
mod test_channel_read_oracle;
#[path = "../test_classes.rs"]
mod test_classes;
#[path = "../test_corruptinput.rs"]
mod test_corruptinput;
#[path = "../test_deferred_fixtures.rs"]
mod test_deferred_fixtures;
#[path = "../test_fitstable.rs"]
mod test_fitstable;
#[path = "../test_fitstable_oracle.rs"]
mod test_fitstable_oracle;
#[path = "../test_fixture_full_dump_oracle.rs"]
mod test_fixture_full_dump_oracle;
#[path = "../test_fixture_read_warnings_oracle.rs"]
mod test_fixture_read_warnings_oracle;
#[path = "../test_frame_load.rs"]
mod test_frame_load;
#[path = "../test_frameset_variant_link_oracle.rs"]
mod test_frameset_variant_link_oracle;
#[path = "../test_frameset_variants_oracle.rs"]
mod test_frameset_variants_oracle;
#[path = "../test_framesetload.rs"]
mod test_framesetload;
#[path = "../test_fuzz_regressions.rs"]
mod test_fuzz_regressions;
#[path = "../test_hardening_oracle.rs"]
mod test_hardening_oracle;
#[path = "../test_keymap.rs"]
mod test_keymap;
#[path = "../test_keymap_properties.rs"]
mod test_keymap_properties;
#[path = "../test_keymap_serial.rs"]
mod test_keymap_serial;
#[path = "../test_mapping_load.rs"]
mod test_mapping_load;
#[path = "../test_native_errors.rs"]
mod test_native_errors;
#[path = "../test_native_roundtrip_all.rs"]
mod test_native_roundtrip_all;
#[path = "../test_nesting_limits.rs"]
mod test_nesting_limits;
#[path = "../test_object_id_oracle.rs"]
mod test_object_id_oracle;
#[path = "../test_report.rs"]
mod test_report;
#[path = "../test_section_load.rs"]
mod test_section_load;
#[path = "../test_serialisation.rs"]
mod test_serialisation;
#[path = "../test_show_tostring_oracle.rs"]
mod test_show_tostring_oracle;
#[path = "../test_size_limits.rs"]
mod test_size_limits;
#[path = "../test_table.rs"]
mod test_table;
#[path = "../test_table_oracle.rs"]
mod test_table_oracle;
#[path = "../test_xmlchan.rs"]
mod test_xmlchan;
#[path = "../test_xmlchan_corpus.rs"]
mod test_xmlchan_corpus;
#[path = "../test_yamlchan.rs"]
mod test_yamlchan;
#[path = "../test_yamlchan_corpus.rs"]
mod test_yamlchan_corpus;
#[path = "../test_yamlchan_mutation.rs"]
mod test_yamlchan_mutation;
#[path = "../test_yamlchan_native.rs"]
mod test_yamlchan_native;
#[path = "../test_yamlchan_write.rs"]
mod test_yamlchan_write;
