// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! FITS headers and binary tables: cards in and out, reads and writes, the
//! tables of a `-TAB` header, and the warnings of a read.

use std::path::Path;

use ast_js::Fault;
use ast_js::fits::{
    cards, column_data, column_from_strings, column_names, column_strings, column_type,
    new_fitschan, new_table, put_card_array, read, tables_from_keymap, tables_to_keymap, write,
};
use ast_js::objects::{self, Wrapped};
use starlink_ast::error::ErrorCode;
use starlink_ast::fitstable::{ColumnData, FitsTable};
use starlink_ast::frames::{BasicFrameBuilder, Frame, FrameRef, FrameSet, SpecFrame, SpecSystem};
use starlink_ast::mappings::{LutMap, ZoomMap};
use starlink_ast::{AnyObject, AstType, Channel, FitsChan, PolyTan, SipReplace};

fn header_lines(name: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../starlink-ast/tests/fixtures/wcsconv/inputs")
        .join(name);
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

fn fitschan_of(lines: &[String]) -> FitsChan {
    let mut chan = new_fitschan("").unwrap();
    put_card_array(&mut chan, lines).unwrap();
    chan
}

fn read_frameset(chan: &mut FitsChan) -> FrameSet {
    match read(chan).unwrap() {
        Some(Wrapped::FrameSet(frameset)) => *frameset,
        other => panic!("expected a FrameSet, read {other:?}"),
    }
}

fn native(frameset: &FrameSet) -> String {
    objects::to_native(&objects::frame_to_any(frameset).unwrap(), None, None).unwrap()
}

/// The FITS-WCS cards `frameset` is written as.
fn written(frameset: &FrameSet) -> Vec<String> {
    let mut chan = new_fitschan("Encoding=FITS-WCS").unwrap();
    assert_eq!(
        write(&mut chan, &AnyObject::FrameSet(frameset.clone())).unwrap(),
        1
    );
    cards(&mut chan).unwrap()
}

#[test]
fn a_header_as_one_string_or_as_cards_gives_the_same_fitschan() {
    let lines = header_lines("tan-cdmatrix.head");
    let joined: String = lines.iter().map(|card| format!("{card:<80}")).collect();
    let mut from_string = new_fitschan("").unwrap();
    from_string.put_cards(&joined).unwrap();
    let mut from_array = fitschan_of(&lines);
    assert_eq!(
        cards(&mut from_string).unwrap(),
        cards(&mut from_array).unwrap()
    );
    assert_eq!(from_string.card().unwrap(), from_array.card().unwrap());
    assert_eq!(from_array.card().unwrap(), 1);
}

/// The constructor's options reach the typed attributes and the read.
#[test]
fn integer_options_are_the_typed_values() {
    let chan = new_fitschan("SipReplace=1,PolyTan=5").unwrap();
    assert_eq!(chan.sip_replace(), SipReplace::PolyFit);
    assert_eq!(chan.poly_tan(), PolyTan::Yes);

    // PV1_4 is a distortion coefficient under the distorted TAN convention
    // and the LATPOLE of the published standard, which PolyTan decides
    // between.
    let mut lines = header_lines("tan-cdmatrix.head");
    lines.push("PV1_4   =                  0.5".to_string());
    let read_with = |options: &str| {
        let mut chan = new_fitschan(options).unwrap();
        put_card_array(&mut chan, &lines).unwrap();
        native(&read_frameset(&mut chan))
    };
    let standard = read_with("PolyTan=0");
    let distorted = read_with("PolyTan=1");
    assert_ne!(standard, distorted);
    assert_eq!(read_with(""), standard);
    assert_eq!(read_with("PolyTan=-1"), standard);
    assert_eq!(read_with("SipReplace=1,PolyTan=5"), distorted);
}

#[test]
fn putting_cards_replaces_those_held() {
    // The header held is the longer, so that overwriting card by card would
    // leave some of it behind.
    let mut chan = fitschan_of(&header_lines("sip2.head"));
    let lines = header_lines("tan-cdmatrix.head");
    put_card_array(&mut chan, &lines).unwrap();
    assert_eq!(
        cards(&mut chan).unwrap(),
        cards(&mut fitschan_of(&lines)).unwrap()
    );
}

#[test]
fn cards_leaves_the_current_card_where_it_was() {
    let mut chan = fitschan_of(&header_lines("tan-cdmatrix.head"));
    let ncard = chan.ncard().unwrap();
    let all = cards(&mut chan).unwrap();
    assert_eq!(all.len(), ncard);
    for at in [1, 5, ncard + 1] {
        chan.set_card(at as i64).unwrap();
        assert_eq!(cards(&mut chan).unwrap(), all);
        assert_eq!(chan.card().unwrap(), at);
    }
}

#[test]
fn a_read_gives_the_frameset_then_nothing() {
    let mut chan = fitschan_of(&header_lines("tan-cdmatrix.head"));
    assert!(matches!(read(&mut chan), Ok(Some(Wrapped::FrameSet(_)))));
    assert!(matches!(read(&mut chan), Ok(None)));
}

#[test]
fn an_unreadable_header_is_the_library_s_error() {
    // The "error-unknown-projection" case of the FitsChan error tests.
    let lines: Vec<String> = [
        "NAXIS1  =                  100",
        "NAXIS2  =                  100",
        "CTYPE1  = 'RA---XXX'",
        "CTYPE2  = 'DEC--XXX'",
        "CRVAL1  =              180.000",
        "CRVAL2  =               45.000",
        "CRPIX1  =               50.000",
        "CRPIX2  =               50.000",
        "CDELT1  =              -0.0100",
        "CDELT2  =               0.0100",
    ]
    .map(str::to_string)
    .to_vec();
    match read(&mut fitschan_of(&lines)) {
        Err(Fault::Ast(e)) => assert_eq!(e.code(), ErrorCode::Bdfts),
        other => panic!("expected the library's error, got {other:?}"),
    }
}

#[test]
fn native_text_between_does_not_change_the_cards_written() {
    let frameset = read_frameset(&mut fitschan_of(&header_lines("tan-cdmatrix.head")));
    let direct = written(&frameset);
    let Wrapped::FrameSet(through_native) = objects::from_native(&native(&frameset)).unwrap()
    else {
        panic!("the Native text holds a FrameSet");
    };
    assert_eq!(written(&through_native), direct);
}

#[test]
fn an_object_the_encoding_cannot_hold_is_not_written() {
    let mut chan = new_fitschan("Encoding=FITS-WCS").unwrap();
    let zoom = AnyObject::from_mapping(&ZoomMap::new(2, 2.5).unwrap()).unwrap();
    assert_eq!(write(&mut chan, &zoom).unwrap(), 0);
}

/// The cards and tables of a spectral axis written as `WAVE-TAB`.
fn tab_header() -> (Vec<String>, Vec<(String, FitsTable)>) {
    let mut wave = SpecFrame::new(SpecSystem::Wavelen);
    wave.set_unit(1, "nm").unwrap();
    let pixels = BasicFrameBuilder::new(1).domain("PIXELS").build().unwrap();
    let mut frameset = FrameSet::new(Box::new(pixels));
    frameset
        .add_frame(
            FrameRef::Base,
            Box::new(LutMap::new(&[0.0, 0.5, 1.5, 3.0, 5.0], 1.0, 1.0).unwrap()),
            Box::new(wave),
        )
        .unwrap();
    let mut chan = new_fitschan("Encoding=FITS-WCS, CDMatrix=1, TabOK=1").unwrap();
    assert_eq!(write(&mut chan, &AnyObject::FrameSet(frameset)).unwrap(), 1);
    let tables = tables_from_keymap(chan.get_tables()).unwrap();
    (cards(&mut chan).unwrap(), tables)
}

#[test]
fn tab_tables_put_up_front_or_supplied_on_demand_read_alike() {
    let (lines, tables) = tab_header();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].0, "WCS-TAB");
    assert!(lines.iter().any(|card| card.contains("WAVE-TAB")));

    let mut up_front = new_fitschan("TabOK=1").unwrap();
    put_card_array(&mut up_front, &lines).unwrap();
    let borrowed: Vec<(String, &FitsTable)> = tables
        .iter()
        .map(|(name, table)| (name.clone(), table))
        .collect();
    up_front
        .put_tables(&tables_to_keymap(&borrowed).unwrap())
        .unwrap();
    let a = read_frameset(&mut up_front);

    let mut on_demand = new_fitschan("TabOK=1").unwrap();
    put_card_array(&mut on_demand, &lines).unwrap();
    let table = tables[0].1.clone();
    on_demand.set_table_source(move |extnam: &str, _: i32, _: i32| {
        assert_eq!(extnam, "WCS-TAB");
        Ok(Some(table.clone()))
    });
    let b = read_frameset(&mut on_demand);
    assert_eq!(native(&a), native(&b));
}

#[test]
fn column_types_are_named_as_javascript_names_them() {
    for (name, ty) in [
        ("byte", AstType::Byte),
        ("short", AstType::SInt),
        ("int", AstType::Int),
        ("long", AstType::KInt),
        ("float", AstType::Float),
        ("double", AstType::Double),
        ("string", AstType::String),
    ] {
        assert_eq!(column_type(name).unwrap(), ty, "{name}");
    }
    for bad in ["quad", "Long", ""] {
        assert!(matches!(column_type(bad), Err(Fault::Range(_))), "{bad:?}");
    }
}

fn seven_columns() -> Vec<(&'static str, ColumnData)> {
    vec![
        ("byte", ColumnData::Byte(vec![0, 7, 255])),
        ("short", ColumnData::SInt(vec![-32768, 0, 32767])),
        ("int", ColumnData::Int(vec![i32::MIN, 1, i32::MAX])),
        ("long", ColumnData::KInt(vec![i64::MIN, 2, i64::MAX])),
        ("float", ColumnData::Float(vec![-1.5, 0.25, 3.0e38])),
        ("double", ColumnData::Double(vec![-1.5e300, 0.1, 2.0])),
        (
            "string",
            ColumnData::String {
                len: 5,
                values: vec![b"hello".to_vec(), b"to   ".to_vec(), b"world".to_vec()],
            },
        ),
    ]
}

/// A table with one column of each type, three rows.
fn table_of_seven() -> FitsTable {
    let mut table = new_table(None).unwrap();
    for (name, data) in seven_columns() {
        table
            .add_column(name, column_type(name).unwrap(), &[], "")
            .unwrap();
        table.put_column_data(name, &data).unwrap();
    }
    table
}

fn column(table: &FitsTable, name: &str) -> ColumnData {
    table.get_column_data(name, 0.0, 0.0, None).unwrap()
}

#[test]
fn each_column_type_returns_the_data_put() {
    let table = table_of_seven();
    assert_eq!(
        column_names(&table),
        ["BYTE", "SHORT", "INT", "LONG", "FLOAT", "DOUBLE", "STRING"]
    );
    for (name, data) in seven_columns() {
        assert_eq!(column(&table, name), data, "{name}");
    }
}

#[test]
fn a_table_put_into_a_fitschan_is_unchanged_and_usable() {
    let mut table = table_of_seven();
    let before: Vec<ColumnData> = seven_columns()
        .iter()
        .map(|(name, _)| column(&table, name))
        .collect();
    let mut chan = new_fitschan("").unwrap();
    chan.put_tables(&tables_to_keymap(&[("T1".to_string(), &table)]).unwrap())
        .unwrap();
    for ((name, _), data) in seven_columns().iter().zip(&before) {
        assert_eq!(&column(&table, name), data, "{name}");
    }
    table
        .put_column_data("double", &ColumnData::Double(vec![4.0, 5.0, 6.0]))
        .unwrap();
    assert_eq!(
        column(&table, "double"),
        ColumnData::Double(vec![4.0, 5.0, 6.0])
    );
    let stored = tables_from_keymap(chan.get_tables()).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(column(&stored[0].1, "double"), before[5]);
}

#[test]
fn a_read_reports_its_own_warnings() {
    let mut chan = fitschan_of(&header_lines("tan-zeropv.head"));
    read(&mut chan).unwrap();
    assert!(
        chan.warning_texts().iter().any(|w| w.contains("PV2_1")),
        "{:?}",
        chan.warning_texts()
    );
    put_card_array(&mut chan, &header_lines("tan-cdmatrix.head")).unwrap();
    read(&mut chan).unwrap();
    assert!(
        chan.warning_texts().is_empty(),
        "{:?}",
        chan.warning_texts()
    );
    let mut quiet = new_fitschan("ReportLevel=0").unwrap();
    put_card_array(&mut quiet, &header_lines("tan-zeropv.head")).unwrap();
    read(&mut quiet).unwrap();
    assert!(
        quiet.warning_texts().is_empty(),
        "{:?}",
        quiet.warning_texts()
    );
}

#[test]
fn new_table_takes_its_header_from_a_fitschan() {
    let mut header = new_fitschan("").unwrap();
    put_card_array(
        &mut header,
        &[
            "XTENSION= 'BINTABLE'",
            "BITPIX  =                    8",
            "NAXIS   =                    2",
            "NAXIS1  =                    8",
            "NAXIS2  =                    0",
            "PCOUNT  =                    0",
            "GCOUNT  =                    1",
            "TFIELDS =                    1",
            "TFORM1  = '1D      '",
            "TTYPE1  = 'COORDS  '",
            "EXTNAME = 'WCS-TAB '",
        ]
        .map(str::to_string),
    )
    .unwrap();
    let table = new_table(Some(&mut header)).unwrap();
    assert_eq!(column_names(&table), ["COORDS"]);
}

#[test]
fn strings_cross_as_a_column_padded_with_nulls() {
    let strings: Vec<String> = ["hello", "to", "wörld", ""].map(str::to_string).to_vec();
    let data = column_from_strings(&strings).unwrap();
    let ColumnData::String { len, values } = &data else {
        panic!("a string column, got {data:?}");
    };
    assert_eq!(*len, "wörld".len());
    assert_eq!(values[1], b"to\0\0\0\0");
    assert_eq!(column_strings(values), strings);

    let mut table = new_table(None).unwrap();
    table.add_column("s", AstType::String, &[], "").unwrap();
    table.put_column_data("s", &data).unwrap();
    let ColumnData::String { values, .. } = column_data(&table, "s").unwrap() else {
        panic!("a string column");
    };
    assert_eq!(column_strings(&values), strings);
}

#[test]
fn a_string_holding_a_null_is_a_range_fault() {
    let strings: Vec<String> = ["one", "t\0wo"].map(str::to_string).to_vec();
    match column_from_strings(&strings) {
        Err(Fault::Range(message)) => assert!(message.contains("element 2 of data"), "{message}"),
        other => panic!("a Range fault, got {other:?}"),
    }
}

#[test]
fn a_null_float_reads_as_nan() {
    let mut table = new_table(None).unwrap();
    table.add_column("d", AstType::Double, &[], "").unwrap();
    table.add_column("f", AstType::Float, &[], "").unwrap();
    table
        .put_column_data("d", &ColumnData::Double(vec![1.0, f64::NAN]))
        .unwrap();
    table
        .put_column_data("f", &ColumnData::Float(vec![f32::NAN, 2.0]))
        .unwrap();
    let ColumnData::Double(d) = column_data(&table, "d").unwrap() else {
        panic!("a double column");
    };
    assert_eq!(d[0], 1.0);
    assert!(d[1].is_nan());
    let ColumnData::Float(f) = column_data(&table, "f").unwrap() else {
        panic!("a float column");
    };
    assert!(f[0].is_nan());
    assert_eq!(f[1], 2.0);
}
