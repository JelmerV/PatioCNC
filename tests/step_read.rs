//! The Part 21 reader (`step::part21`): every form a value can have, how entities are written, and files that are damaged or made
//! to do harm. The solids it is read for are in `step_solids.rs`; random damage to whole files is in `hostile.rs`.
use patiocnc_core::step::part21::{Depths, Entity, Table, Value};
use patiocnc_core::step::{MAX_BYTES, MAX_DEPTH, MAX_ENTITIES, MAX_VALUES};
use std::time::Instant;

/// A file with `data` as its DATA section.
fn file(data: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('ENDSEC;','',(''),(''),'','','');\n\
         FILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nENDSEC;\nDATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

fn refusal(bytes: &[u8]) -> String {
    match Table::read(bytes) {
        Ok(t) => panic!("read {} entities instead of refusing", t.len()),
        Err(e) => e,
    }
}

fn refused(data: &str) -> String {
    refusal(file(data).as_bytes())
}

fn check(t: &Table, id: u64) -> Result<(), String> {
    Depths::new(t).check(t.get(id).unwrap())
}

#[test]
fn every_form_of_a_value_is_read() {
    let s = file("#1=THING($,*,42,-7,+3,1.5,-2.,1.E3,2.5E-03,1E-2,'text',.MILLI.,\"0FA\",#2,(),(1,(2.,#2)),LENGTH_MEASURE(25.4),.T.,.F.);\n#2=OTHER();");
    let t = Table::read(s.as_bytes()).unwrap();
    assert_eq!(t.len(), 2);
    let e = t.get(1).unwrap();
    let r = e.simple().unwrap();
    assert_eq!((r.name(), r.len()), ("THING", 19));
    assert!(matches!(r.value(0), Ok(Value::Omitted)) && r.is_omitted(0).unwrap());
    assert!(matches!(r.value(1), Ok(Value::Derived)) && !r.is_omitted(1).unwrap());
    let whole: Vec<i64> = (2..5).map(|i| r.integer(i).unwrap()).collect();
    assert_eq!(whole, [42, -7, 3]);
    let real: Vec<f64> = (2..10).map(|i| r.number(i).unwrap()).collect();
    assert_eq!(real, [42.0, -7.0, 3.0, 1.5, -2.0, 1000.0, 0.0025, 0.01]);
    assert_eq!(r.text(10).unwrap(), "text");
    assert_eq!(r.word(11).unwrap(), "MILLI");
    assert!(matches!(r.value(12), Ok(Value::Binary("0FA"))));
    assert_eq!(r.entity(13).unwrap().type_name(), "OTHER");
    assert_eq!(r.list(14).unwrap().len(), 0);
    let mut nested = r.list(15).unwrap();
    assert_eq!(nested.next().unwrap().number(), Some(1.0));
    let Some(Value::List(inner)) = nested.next() else {
        panic!("a list in a list");
    };
    assert_eq!(inner.len(), 2);
    assert!(nested.next().is_none());
    let m = r.record(16).unwrap();
    assert_eq!((m.name(), m.number(0).unwrap()), ("LENGTH_MEASURE", 25.4));
    // the value after a nested one is still found
    assert_eq!((r.flag(17), r.flag(18)), (Ok(true), Ok(false)));
}

#[test]
fn a_list_is_read_as_a_whole_or_not_at_all() {
    let s = file("#1=T((1,2.5,3),(#2,#1),(1,'x'),(4,5));#2=U();");
    let t = Table::read(s.as_bytes()).unwrap();
    let r = t.get(1).unwrap().simple().unwrap();
    assert_eq!(r.numbers(0).unwrap(), [1.0, 2.5, 3.0]);
    assert_eq!(r.integers(3).unwrap(), [4, 5]);
    let ids: Vec<u64> = r.entities(1).unwrap().iter().map(Entity::id).collect();
    assert_eq!(ids, [2, 1]);
    assert_eq!(
        r.numbers(2).unwrap_err(),
        "#1 T: value 3 should be a list of numbers, but is a text"
    );
    assert!(r.integers(0).unwrap_err().contains("whole numbers"));
}

#[test]
fn a_wrong_value_is_an_error_that_names_the_entity() {
    let s = file("#12=CIRCLE('',#13,'x');\n#14=X(.MAYBE.);");
    let t = Table::read(s.as_bytes()).unwrap();
    let r = t.get(12).unwrap().simple().unwrap();
    let errors = [
        r.number(2).unwrap_err(),
        r.number(3).unwrap_err(),
        r.entity(1).err().unwrap(),
        r.list(0).err().unwrap(),
        t.get(14).unwrap().simple().unwrap().flag(0).unwrap_err(),
    ];
    assert_eq!(
        errors,
        [
            "#12 CIRCLE: value 3 should be a number, but is a text",
            "#12 CIRCLE: value 4 is missing (it has 3)",
            "#12 CIRCLE: refers to #13, which the file does not have",
            "#12 CIRCLE: value 1 should be a list, but is a text",
            "#14 X: value 1 should be .T. or .F., but is a word",
        ]
    );
}

#[test]
fn comments_and_line_breaks_may_stand_anywhere_between_values() {
    let s = file(
        "/* first; #9=NO(); */#1 =\r\n  LINE /* a */ ( 'a /* text */ b' ,\n\t#2/**/,\r\n/* * / ** */ ( 1. , 2. )\n) ;\\N\\#2=P();",
    );
    let t = Table::read(s.as_bytes()).unwrap();
    assert_eq!(t.len(), 2);
    let r = t.get(1).unwrap().simple().unwrap();
    assert_eq!(r.text(0).unwrap(), "a /* text */ b");
    assert_eq!(r.numbers(2).unwrap(), [1.0, 2.0]);
}

#[test]
fn references_go_forward_and_back_and_the_order_of_the_file_is_kept() {
    let s = file("#30=A(#5);#5=B(#30,#7);#7=C();");
    let t = Table::read(s.as_bytes()).unwrap();
    let order: Vec<(usize, u64)> = t.entities().map(|e| (e.place(), e.id())).collect();
    assert_eq!(order, [(0, 30), (1, 5), (2, 7)]);
    let b = t.get(30).unwrap().simple().unwrap().entity(0).unwrap();
    assert_eq!(b.label(), "#5 B");
    assert_eq!(
        b.simple()
            .unwrap()
            .entity(1)
            .unwrap()
            .record("C")
            .map(|r| r.len()),
        Some(0)
    );
    assert!(t.get(6).is_none());
}

#[test]
fn a_complex_entity_has_a_record_for_each_type() {
    let s = file("#1=(LENGTH_UNIT()NAMED_UNIT(*)\n SI_UNIT(.MILLI.,.METRE.));\n#2=SI_UNIT($,.METRE.);#3=!OWN_TYPE(1);");
    let t = Table::read(s.as_bytes()).unwrap();
    let e = t.get(1).unwrap();
    assert!(e.is_complex() && e.simple().is_none());
    assert_eq!(e.type_name(), "LENGTH_UNIT+NAMED_UNIT+SI_UNIT");
    assert_eq!(e.record("SI_UNIT").unwrap().word(0).unwrap(), "MILLI");
    assert!(e.is("LENGTH_UNIT") && !e.is("METRE"));
    let simple = t.get(2).unwrap();
    assert!(!simple.is_complex() && simple.is("SI_UNIT"));
    assert_eq!(t.get(3).unwrap().type_name(), "!OWN_TYPE");
}

#[test]
fn texts_are_decoded() {
    let cases = [
        ("it''s", "it's"),
        ("", ""),
        (r"Zijwand 6\S\5", "Zijwand 6µ"),
        (r"\X\E9t\X\E9", "été"),
        (r"\X2\00E9004D\X0\!", "éM!"),
        // broken over lines
        ("\\X2\\00E9\n00\r\nEA\\X0\\", "éê"),
        (r"\X2\D83DDE00\X0\ \X4\0001F600\X0\", "😀 😀"),
        (r"a\\b", r"a\b"),
        (r"\PB\a\N\b", "a b"),
        ("broken\r\n over lines", "broken over lines"),
        ("é direct", "é direct"),
        // directives that make no sense stay as they are written
        (r"\X2\00E\X0\", r"\X2\00E\X0\"),
        (r"\X2\00E9", r"\X2\00E9"),
        (r"\X\é", r"\X\é"),
        (r"C:\temp\", r"C:\temp\"),
    ];
    for (raw, want) in cases {
        let s = file(&format!("#1=T('{raw}');"));
        let t = Table::read(s.as_bytes()).unwrap();
        let got = t.get(1).unwrap().simple().unwrap().text(0).unwrap();
        assert_eq!(got, want, "{raw}");
    }
}

#[test]
fn the_sections_of_later_editions_and_a_second_data_section_are_accepted() {
    let s = "\u{feff}ISO-10303-21;HEADER;FILE_NAME('a;ENDSEC;b');/* ENDSEC; */ENDSEC;ANCHOR;<a>=#1;ENDSEC;REFERENCE;#9=<x#y>;ENDSEC;\
             DATA('one',('S'));#1=A();ENDSEC;DATA;#2=B(#1);ENDSEC;END-ISO-10303-21;SIGNATURE;anything 'at all";
    let t = Table::read(s.as_bytes()).unwrap();
    assert_eq!(t.len(), 2);
    assert!(!t.is_empty() && t.get(2).unwrap().is("B"));
}

#[test]
fn a_file_cut_off_anywhere_is_refused() {
    let s = file("#1=LINE('it''s',#2,(1.,\"0F\"),.T.); /* c */\n#2=(A()B(LENGTH_MEASURE(2)));");
    let whole = s.trim_end();
    assert!(Table::read(whole.as_bytes()).is_ok());
    for n in 0..whole.len() {
        let e = refusal(&whole.as_bytes()[..n]);
        assert!(!e.is_empty() && e.len() < 200, "cut at {n}: {e}");
    }
    let e = refusal(&whole.as_bytes()[..whole.len() - "END-ISO-10303-21;".len()]);
    assert_eq!(e, "the file is cut off: it ends before END-ISO-10303-21");
}

#[test]
fn text_that_is_not_part_21_is_refused_with_its_line() {
    // the DATA section starts on line 8
    let cases = [
        ("#1=A(1 2);", "line 8: expected ,"),
        ("\n#1=A(1,);", "line 9: expected a value"),
        ("#1=A(1..2);", "line 8: expected ,"),
        ("#1=A(-);", "line 8: not a number"),
        ("#1=A(1.E);", "line 8: not a number"),
        ("#1=A(1.E999);", "line 8: a number is too large"),
        (
            "#1=A(99999999999999999999);",
            "line 8: a number is too large",
        ),
        (
            "#99999999999999999999=A();",
            "line 8: an entity number is too large",
        ),
        ("#=A();", "line 8: expected a number after #"),
        ("#1=A(.T);", "line 8: expected a word between dots"),
        ("#1=A(\"xyz\");", "line 8: not binary data"),
        ("#1=a();", "line 8: expected a name in capitals"),
        ("#1=();", "line 8: an entity without a type"),
        ("#1=A;", "line 8: expected ("),
        ("#1=A()", "line 9: expected ;"),
        ("#1=A(@7);", "line 8: expected a value"),
        (
            "&SCOPE #1=A(); ENDSCOPE",
            "line 8: expected a name in capitals",
        ),
        ("A();", "line 8: expected an entity (#…) or ENDSEC"),
        ("#1=A('no end);", "line 8: a text does not end"),
        ("/* no end", "line 8: a comment does not end"),
        ("#1=A();\n#1=B();", "#1 is in the file twice"),
    ];
    for (data, want) in cases {
        assert_eq!(refused(data), want, "{data}");
    }
    let e = "not a STEP file: it does not start with ISO-10303-21";
    assert_eq!(refusal(b""), e);
    assert_eq!(refusal(b"0\nSECTION\n2\nHEADER\n"), e);
    assert_eq!(
        refusal(b"ISO-10303-21;HEADER;ENDSEC;END-ISO-10303-21;"),
        "the file has no DATA section"
    );
    assert_eq!(
        refusal(b"ISO-10303-21;WHAT;ENDSEC;END-ISO-10303-21;"),
        "line 1: unknown section WHAT"
    );
}

#[test]
fn a_file_that_is_not_utf_8_is_refused() {
    let mut b = file("#1=A('x');").into_bytes();
    let at = b.iter().rposition(|&c| c == b'x').unwrap();
    b[at] = 0xe9;
    assert_eq!(
        refusal(&b),
        format!(
            "not a STEP text file: byte {} is not valid text (UTF-8)",
            at + 1
        )
    );
    // a zipped file (.stpZ)
    assert!(refusal(b"PK\x03\x04\x14\x00\xff\xfe").contains("not a STEP text file"));
}

#[test]
fn a_ring_of_references_is_refused_where_it_closes() {
    let s =
        file("#1=A(#1);#2=A(#3);#3=B(#4);#4=C(#2);#5=A((1,(#3)));#6=OK(#7,#7);#7=OK();#8=A(#9);");
    let t = Table::read(s.as_bytes()).unwrap();
    // reading alone does not follow references
    assert_eq!(t.len(), 8);
    let mut d = Depths::new(&t);
    let mut check = |id| d.check(t.get(id).unwrap());
    let ring = Err("#2 A: refers back to itself through #4".to_string());
    assert_eq!(
        check(1),
        Err("#1 A: refers back to itself through #1".to_string())
    );
    assert_eq!(check(2), ring);
    // the same answer again, and for everything that leads into the ring
    assert_eq!(check(2), ring);
    assert_eq!(check(5), ring);
    assert_eq!(check(6), Ok(()));
    assert_eq!(
        check(8),
        Err("#8 A: refers to #9, which the file does not have".to_string())
    );
}

#[test]
fn a_chain_of_references_has_a_limit() {
    // #1 → #2 → … → #n
    let chain = |n: usize| {
        let mut s: String = (1..n).map(|i| format!("#{i}=A(#{});", i + 1)).collect();
        s += &format!("#{n}=A();");
        file(&s)
    };
    let s = chain(MAX_DEPTH);
    let t = Table::read(s.as_bytes()).unwrap();
    assert_eq!(check(&t, 1), Ok(()));
    let s = chain(MAX_DEPTH + 1);
    let t = Table::read(s.as_bytes()).unwrap();
    assert_eq!(
        check(&t, 1),
        Err("#1 A: its references go deeper than 64 entities".to_string())
    );
    // the limit counts from the entity that is checked, whatever was checked before it
    assert_eq!(check(&t, 2), Ok(()));
    let mut d = Depths::new(&t);
    assert!(d.check(t.get(1).unwrap()).is_err() && d.check(t.get(2).unwrap()).is_ok());
    // as long as a file can make it
    let s = chain(200_000);
    let t = Table::read(s.as_bytes()).unwrap();
    assert!(check(&t, 1).is_err());
}

#[test]
fn nesting_has_a_limit() {
    let nest = |n: usize| format!("#1=A{}{};", "(".repeat(n), ")".repeat(n));
    assert!(Table::read(file(&nest(MAX_DEPTH)).as_bytes()).is_ok());
    let e = "line 8: lists nest deeper than 64";
    assert_eq!(refused(&nest(MAX_DEPTH + 1)), e);
    assert_eq!(refused(&nest(5_000_000)), e);
    assert_eq!(refused(&format!("#1=A({}", "B(".repeat(1_000_000))), e);
}

#[test]
fn a_file_beyond_the_limits_is_refused_quickly() {
    let t = Instant::now();
    assert_eq!(
        refusal(&vec![b' '; MAX_BYTES + 1]),
        "the file is 65 MB; at most 64 MB can be read"
    );
    let many: String = (0..=MAX_ENTITIES).map(|i| format!("#{i}=A();")).collect();
    assert_eq!(refused(&many), "the file has more than 2000000 entities");
    let values = format!("#1=A({}1);", "1,".repeat(MAX_VALUES));
    assert_eq!(refused(&values), "the file has more than 16000000 values");
    assert!(t.elapsed().as_secs() < 30, "took {:?}", t.elapsed());
}
