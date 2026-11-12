//! The pins writer edits only the `[expect."<variant>"]` block and keeps every comment.
mod common;
use common::*;
use keyword_pir_recipe::pins::{read_pins, write_pins};
use keyword_pir_recipe::{PinTable, PinValue, Recipe};

fn pins(kv: &[(&str, PinValue)]) -> PinTable {
    kv.iter()
        .map(|(k, v)| ((*k).to_string(), v.clone()))
        .collect()
}

/// A recipe file full of comments, with one empty and one filled block.
fn commented() -> String {
    minimal(
        "# Pins stay EMPTY until the first run.\n\
         # Candidate pin keys: rho, lanes.\n\
         [expect.\"256,d3\"]   # first block\n\
         # rho = 15282\n\
         \n\
         [expect.\"1024,d4\"]\n\
         lanes = 66  # old\n\
         # kept comment inside the block\n\
         rho = 1\n\
         \n\
         # trailing comment of the file\n",
    )
}

fn without_pin_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| {
            let t = l.trim();
            t.is_empty() || t.starts_with('#') || t.starts_with('[')
        })
        .map(String::from)
        .collect()
}

#[test]
fn reads_the_pins_of_each_variant() {
    let p = read_pins(&commented()).unwrap();
    assert_eq!(p.len(), 2);
    assert!(p["256,d3"].is_empty());
    assert_eq!(p["1024,d4"]["lanes"], PinValue::Int(66));
    let r = Recipe::parse(&commented()).unwrap();
    let v = r.find_variant("t-one@1024,d4").unwrap();
    assert_eq!(r.pins(v).unwrap()["rho"], PinValue::Int(1));
    assert!(r.pins(r.find_variant("t-one@256,d4").unwrap()).is_none());
}

#[test]
fn replace_keeps_comments_and_other_blocks_byte_for_byte() {
    let before = commented();
    let new = pins(&[
        ("rho", PinValue::Int(15282)),
        ("expansion", PinValue::Float(1.009)),
        ("status", PinValue::Str("ok \"x\"".into())),
        ("fresh", PinValue::Bool(true)),
    ]);
    let after = write_pins(&before, "1024,d4", &new).unwrap();
    // every non-pin line (comments, blank lines, headers) is unchanged and in the same order
    assert_eq!(without_pin_lines(&before), without_pin_lines(&after));
    assert!(after.contains("# kept comment inside the block"));
    assert!(after.contains("# trailing comment of the file"));
    assert!(after.contains("[expect.\"256,d3\"]   # first block"));
    assert!(!after.contains("lanes = 66"));
    // the parsed pins are exactly the new ones; the other block is untouched
    let p = read_pins(&after).unwrap();
    assert_eq!(p["1024,d4"], new);
    assert!(p["256,d3"].is_empty());
    // the text before the block is identical
    let cut = before.find("[expect.\"1024,d4\"]").unwrap();
    assert_eq!(&before[..cut], &after[..cut]);
    // the whole file still parses as a recipe
    Recipe::parse(&after).unwrap();
}

#[test]
fn writing_the_same_pins_twice_is_idempotent() {
    let new = pins(&[("rho", PinValue::Int(7)), ("lanes", PinValue::Int(66))]);
    let once = write_pins(&commented(), "256,d3", &new).unwrap();
    let twice = write_pins(&once, "256,d3", &new).unwrap();
    assert_eq!(once, twice);
    assert!(once.contains("# rho = 15282"));
}

#[test]
fn append_a_missing_block() {
    let base = minimal("# only a comment\n");
    let new = pins(&[("rho", PinValue::Int(3))]);
    let after = write_pins(&base, "256,d4", &new).unwrap();
    assert!(after.starts_with(&base));
    assert!(after.ends_with("[expect.\"256,d4\"]\nrho = 3\n"));
    assert_eq!(read_pins(&after).unwrap()["256,d4"], new);
    // a file that does not end in a newline
    let no_nl = base.trim_end().to_string();
    let after = write_pins(&no_nl, "256,d4", &new).unwrap();
    assert!(after.starts_with(&no_nl) && read_pins(&after).unwrap().len() == 1);
}

#[test]
fn empty_pins_empty_the_block_but_keep_the_header() {
    let after = write_pins(&commented(), "1024,d4", &PinTable::new()).unwrap();
    assert!(after.contains("[expect.\"1024,d4\"]"));
    assert!(read_pins(&after).unwrap()["1024,d4"].is_empty());
    assert!(after.contains("# kept comment inside the block"));
}

#[test]
fn crlf_files_keep_their_line_endings() {
    let crlf = commented().replace('\n', "\r\n");
    let after = write_pins(&crlf, "1024,d4", &pins(&[("rho", PinValue::Int(2))])).unwrap();
    assert!(!after.replace("\r\n", "").contains('\n'));
    assert_eq!(
        read_pins(&after).unwrap()["1024,d4"]["rho"],
        PinValue::Int(2)
    );
}

#[test]
fn every_recipe_file_round_trips_through_the_writer() {
    for (stem, committed) in recipe_texts() {
        // Some recipes carry written pins (D115): start from the file with every block cleared, which
        // is the layout the writer must round-trip.
        let mut text = committed.clone();
        for v in Recipe::parse_named(&stem, &committed).unwrap().variants() {
            if let Some(key) = v.pin_key() {
                text = write_pins(&text, &key, &PinTable::new()).unwrap();
            }
        }
        let r = Recipe::parse_named(&stem, &text).unwrap();
        for v in r.variants() {
            let Some(key) = v.pin_key() else { continue };
            let new = pins(&[
                ("rho", PinValue::Int(42)),
                ("expansion", PinValue::Float(1.5)),
            ]);
            let after = write_pins(&text, &key, &new).unwrap();
            assert_eq!(without_pin_lines(&text), without_pin_lines(&after), "{v}");
            let again = Recipe::parse_named(&stem, &after).unwrap();
            assert_eq!(again.pins(v).unwrap(), &new);
            // resolving still gives the same hash: pins are not part of what is built
            assert_eq!(
                again.resolve(v).unwrap().hash(),
                r.resolve(v).unwrap().hash()
            );
            // and clearing restores the original text
            let cleared = write_pins(&after, &key, &PinTable::new()).unwrap();
            assert_eq!(cleared, text, "{v}");
        }
    }
}

#[test]
fn bad_keys_and_values_are_refused() {
    assert!(write_pins(&commented(), "abc", &PinTable::new()).is_err());
    assert!(write_pins("not = [toml", "256", &PinTable::new()).is_err());
    assert!(read_pins("[expect.\"x\"]\n").is_err());
    assert!(read_pins("[expect.\"256\"]\nrho = [1]\n").is_err());
}

/// F-TOOLB-30: a NaN pin is refused up front (it never equals itself), not as an "internal check failed".
#[test]
fn a_nan_pin_is_refused_with_its_name() {
    use keyword_pir_recipe::{PinTable, PinValue};
    let mut pins = PinTable::new();
    pins.insert("expansion".into(), PinValue::Float(f64::NAN));
    let text = "[recipe]\nid = \"x\"\n";
    let e = keyword_pir_recipe::pins::write_pins(text, "256", &pins)
        .unwrap_err()
        .to_string();
    assert!(e.contains("`expansion` is NaN"), "{e}");
    assert!(!e.contains("internal check"), "{e}");
    pins.insert("expansion".into(), PinValue::Float(f64::INFINITY));
    assert!(keyword_pir_recipe::pins::write_pins(text, "256", &pins).is_ok());
}
