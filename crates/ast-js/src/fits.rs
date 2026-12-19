// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! FITS headers and binary tables: cards in and out of a FitsChan, its reads
//! and writes, and the tables a `-TAB` header uses.
//!
//! A header given as one string goes to [`FitsChan::put_cards`] unchanged;
//! [`put_card_array`] is its form for an array of cards. Column data crosses
//! as [`ColumnData`], one variant per
//! column type.

use starlink_ast::attributes::Attributes;
use starlink_ast::fitstable::{ColumnData, FitsTable};
use starlink_ast::keymap::KeyMap;
use starlink_ast::{AnyObject, AstType, Channel, FitsChan};

use crate::fault::{Fault, Outcome};
use crate::objects::{Wrapped, wrap};

/// A FitsChan with `options` applied, as C's constructor applies them.
pub fn new_fitschan(options: &str) -> Outcome<FitsChan> {
    let mut chan = FitsChan::new()?;
    if !options.is_empty() {
        chan.set_attributes(options)?;
    }
    Ok(chan)
}

/// Store `cards`, one card each, as `putCards` stores a header given as one
/// string: the cards `chan` held are removed first, and `chan` is rewound
/// (Card cleared) after, so that it can be read at once.
// C: fitschan.c PutCards makes these three calls, with astPutFits told to
// overwrite.
pub fn put_card_array(chan: &mut FitsChan, cards: &[String]) -> Outcome<()> {
    chan.empty_fits()?;
    for card in cards {
        chan.put_fits(card, true)?;
    }
    chan.clear_card()?;
    Ok(())
}

/// The text of every card in `chan`, first to last.
///
/// The current card is left where it was, whether or not the cards are read.
pub fn cards(chan: &mut FitsChan) -> Outcome<Vec<String>> {
    let card = chan.card()?;
    chan.clear_card()?;
    let mut all = Vec::new();
    let found = loop {
        match chan.find_fits("%f", true) {
            Ok(Some(text)) => all.push(text),
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    let restored = chan.set_card(card as i64);
    found?;
    restored?;
    Ok(all)
}

/// The next object a read of `chan` gives, in its role, or `None` if there
/// is none.
pub fn read(chan: &mut FitsChan) -> Outcome<Option<Wrapped>> {
    chan.read()?.map(wrap).transpose()
}

/// Write `object` to `chan`; the number of objects written, 0 if the
/// encoding cannot represent it.
pub fn write(chan: &mut FitsChan, object: &AnyObject) -> Outcome<usize> {
    Ok(chan.write(object)?)
}

/// A KeyMap holding a copy of each table under its name, for
/// [`FitsChan::put_tables`].
pub fn tables_to_keymap(tables: &[(String, &FitsTable)]) -> Outcome<KeyMap> {
    let mut map = KeyMap::new();
    for (name, table) in tables {
        map.put_0a(name, AnyObject::FitsTable(Box::new((*table).clone())), None)?;
    }
    Ok(map)
}

/// The tables `tables` holds, each with its name, in the KeyMap's order;
/// none if there is no KeyMap.
///
/// An entry that is not a FitsTable is a [`Fault::Unsupported`].
pub fn tables_from_keymap(tables: Option<KeyMap>) -> Outcome<Vec<(String, FitsTable)>> {
    let Some(map) = tables else {
        return Ok(Vec::new());
    };
    (0..map.map_size())
        .map(|i| {
            let name = map.map_key(i)?;
            match map.get_0a(&name)? {
                Some(Some(AnyObject::FitsTable(table))) => Ok((name, *table)),
                _ => Err(Fault::Unsupported(format!(
                    "the entry \"{name}\" is not a FitsTable"
                ))),
            }
        })
        .collect()
}

/// The column type JavaScript names `name`: `"byte"`, `"short"`, `"int"`,
/// `"long"`, `"float"`, `"double"` or `"string"`; any other name is a
/// [`Fault::Range`].
pub fn column_type(name: &str) -> Outcome<AstType> {
    Ok(match name {
        "byte" => AstType::Byte,
        "short" => AstType::SInt,
        "int" => AstType::Int,
        "long" => AstType::KInt,
        "float" => AstType::Float,
        "double" => AstType::Double,
        "string" => AstType::String,
        _ => {
            return Err(Fault::Range(format!(
                "\"{name}\" is not a column type: give \"byte\", \"short\", \"int\", \
                 \"long\", \"float\", \"double\" or \"string\""
            )));
        }
    })
}

/// A FitsTable, empty or with the columns and parameters `header`
/// describes.
pub fn new_table(header: Option<&mut FitsChan>) -> Outcome<FitsTable> {
    Ok(match header {
        Some(header) => FitsTable::from_header(header)?,
        None => FitsTable::new()?,
    })
}

/// The names of the columns of `table`, in order.
pub fn column_names(table: &FitsTable) -> Vec<String> {
    let table = table.as_table();
    (1..=table.ncolumn())
        .map(|i| {
            table
                .column_name(i)
                .expect("every index up to ncolumn names a column")
        })
        .collect()
}

/// `strings` as the data of a string column: each string's UTF-8 bytes,
/// padded with nulls to the length of the longest. A string holding a null,
/// which would end it, is a [`Fault::Range`].
pub fn column_from_strings(strings: &[String]) -> Outcome<ColumnData> {
    if let Some(i) = strings.iter().position(|s| s.contains('\0')) {
        return Err(Fault::Range(format!(
            "element {} of data holds a NUL character, which ends a FITS string",
            i + 1
        )));
    }
    let len = strings.iter().map(String::len).max().unwrap_or(0);
    let values = strings
        .iter()
        .map(|s| {
            let mut value = s.as_bytes().to_vec();
            value.resize(len, 0);
            value
        })
        .collect();
    Ok(ColumnData::String { len, values })
}

/// The strings of a string column's `values`, each ending at its first null.
pub fn column_strings(values: &[Vec<u8>]) -> Vec<String> {
    values
        .iter()
        .map(|value| {
            let end = value.iter().position(|&b| b == 0).unwrap_or(value.len());
            String::from_utf8_lossy(&value[..end]).into_owned()
        })
        .collect()
}

/// The data of `column` in `table`, every row, with a null float or double
/// value as `NaN`.
pub fn column_data(table: &FitsTable, column: &str) -> Outcome<ColumnData> {
    Ok(table.get_column_data(column, f32::NAN, f64::NAN, None)?)
}
