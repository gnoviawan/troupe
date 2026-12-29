use super::{Letters, Table, words};

/// What is drawn: the head, then the lines.
fn drawn(text: &str) -> Option<Vec<Vec<String>>> {
    let table = Table::of(text)?;
    let head = table.columns.iter().map(|column| column.head.clone()).collect();
    Some(std::iter::once(head).chain(table.rows).collect())
}

fn numbers(text: &str) -> Vec<bool> {
    Table::of(text).expect("a table").columns.iter().map(|column| column.is_number).collect()
}

#[test]
fn each_of_these_files_is_the_same_table() {
    let same = [["Name", "Sold"], ["Kopi, small", "4"], ["Teh", "12"]];
    for (what, text) in [
        ("commas", "Name,Sold\n\"Kopi, small\",4\nTeh,12\n"),
        ("semicolons", "Name;Sold\nKopi, small;4\nTeh;12"),
        ("tabs", "Name\tSold\nKopi, small\t4\nTeh\t12\n"),
        ("line ends of another computer", "Name;Sold\r\nKopi, small;4\r\nTeh;12\r\n"),
        ("a byte order mark", "\u{feff}Name;Sold\nKopi, small;4\nTeh;12\n"),
        ("a first line that says what is between", "sep=;\r\nName;Sold\r\nKopi, small;4\r\nTeh;12\r\n"),
        ("empty lines", "Name;Sold\n\nKopi, small;4\n\n\nTeh;12\n\n"),
        ("quotes around everything", "\"Name\", \"Sold\"\n\"Kopi, small\", \"4\"\n\"Teh\", \"12\"\n"),
    ] {
        assert_eq!(drawn(text).expect(what), same, "{what}");
    }
}

#[test]
fn a_cell_keeps_what_was_written_in_it() {
    let rows = drawn("Name,Note\nBima,\"He said \"\"later\"\"\"\nMia,\"two\nlines\"\nLeo,5\" pipe\n").expect("a table");
    assert_eq!(rows[1..], [["Bima", "He said \"later\""], ["Mia", "two lines"], ["Leo", "5\" pipe"]]);
}

#[test]
fn nothing_is_worked_out() {
    let sum = "=1+2";
    let link = "=HYPERLINK(\"http://example.test\")";
    let rows = drawn(&format!("Name,Sold\n{sum},{sum}\n\"{}\",@SUM(A1)\n", link.replace('"', "\"\""))).expect("a table");
    assert_eq!(rows[1..], [[sum, sum], [link, "@SUM(A1)"]]);
    assert_eq!(numbers(&format!("Name,Sold\nKopi,{sum}\n")), [false, false]);
}

#[test]
fn a_comma_in_a_price_is_not_taken_for_the_end_of_a_column() {
    let rows = drawn("Name;Price\nKopi;12,5\nTeh;8,0\n").expect("a table");
    assert_eq!(rows[1..], [["Kopi", "12,5"], ["Teh", "8,0"]]);
}

#[test]
fn lines_of_different_length_are_filled_up() {
    let rows = drawn("Name,Sold,Note\nKopi,4\nTeh,12,cold,more\n").expect("a table");
    assert_eq!(rows, [["Name", "Sold", "Note", ""], ["Kopi", "4", "", ""], ["Teh", "12", "cold", "more"]]);
}

#[test]
fn what_is_no_table_is_left_as_it_stands() {
    for (what, text) in [
        ("nothing", ""),
        ("one line", "Pak Budi,4"),
        ("words", "Kopi\nTeh\n"),
        ("quotes that never close", "Name,Sold\n\"Kopi,4\nTeh,12\n"),
    ] {
        assert_eq!(Table::of(text), None, "{what}");
    }
}

#[test]
fn amounts_go_to_the_right_and_codes_do_not() {
    for amount in ["4", "-4", "12.5", "12,5", "1,234,567", "1.234.567,89", "1 234", "Rp 15.000", "Rp. 15.000", "$4.50", "-$4.50", "4,50 €", "7 %", "0", "0.5"] {
        assert_eq!(numbers(&format!("Name;Sold\nKopi;{amount}\n")), [false, true], "{amount}");
    }
    for other in ["2026-12-29", "29.12.2026", "08123456789", "+62 812 3456 7890", "007", "4 pcs", "", "-", "1..2"] {
        assert_eq!(numbers(&format!("Name;Sold\nKopi;{other}\n")), [false, false], "{other}");
    }
    // A cell with nothing in it says nothing about its column, and one word is enough.
    assert_eq!(numbers("Name,Sold,Left\nKopi,4,1\nTeh,,some\nSusu,-,3\n"), [false, true, false]);
}

#[test]
fn a_big_table_shows_its_beginning_and_says_how_much_there_is() {
    let lines = |count: usize| std::iter::once("Name,Sold\n".to_owned()).chain((1..count).map(|n| format!("Kopi,{n}\n"))).collect::<String>();
    let all = Table::of(&lines(200)).expect("a table");
    assert_eq!((all.rows.len(), all.rest()), (199, None));
    let long = Table::of(&lines(4120)).expect("a table");
    assert_eq!((long.rows.len(), long.rows[198][1].as_str()), (199, "199"));
    assert_eq!(long.rest().as_deref(), Some("Save a copy to see all 4,120 lines."));

    let row = |columns: usize| (0..columns).map(|n| n.to_string()).collect::<Vec<_>>().join(",") + "\n";
    let wide = Table::of(&row(34).repeat(3)).expect("a table");
    assert_eq!((wide.columns.len(), wide.rows[0].len()), (20, 20));
    assert_eq!(wide.rest().as_deref(), Some("Save a copy to see all 34 columns."));
    let both = Table::of(&row(34).repeat(300)).expect("a table");
    assert_eq!(both.rest().as_deref(), Some("Save a copy to see all 300 lines and 34 columns."));
}

#[test]
fn letters_nobody_can_be_sure_of_are_marked_and_not_guessed() {
    assert_eq!(words("Café;4".into()), Some(("Café;4".to_owned(), Letters::Same)));
    // Written as one byte for each letter, which nothing in the file says.
    assert_eq!(words(b"Caf\xe9;4".to_vec()), Some(("Caf\u{fffd};4".to_owned(), Letters::Lost)));
    let wide = |mark: [u8; 2], of: fn(u16) -> [u8; 2]| mark.into_iter().chain("Café;4".encode_utf16().flat_map(of)).collect::<Vec<u8>>();
    let read = Some(("Café;4".to_owned(), Letters::Other));
    assert_eq!(words(wide([0xff, 0xfe], u16::to_le_bytes)), read);
    assert_eq!(words(wide([0xfe, 0xff], u16::to_be_bytes)), read);
    // A writer that leaves its mark out.
    assert_eq!(words(wide([0xff, 0xfe], u16::to_le_bytes)[2..].to_vec()), read);
    assert_eq!(words(b"PK\x03\x04\0\0".to_vec()), None, "no words at all");
}
