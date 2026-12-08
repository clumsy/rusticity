//! The `column:value` parse: headers in any case, the longest header first,
//! values with spaces up to the next term, free text before the first term,
//! and text that names no column left exactly as typed.
use super::ColumnFilter;

const COLUMNS: &[(usize, &str)] = &[
    (0, "Record name"),
    (1, "Type"),
    (2, "Value/Route traffic to"),
    (3, "TTL (seconds)"),
    (4, "Name"),
    (5, "ARN"),
];

fn parse(text: &str) -> ColumnFilter<'_, usize> {
    ColumnFilter::parse(text, COLUMNS.iter().copied())
}

fn terms(text: &str) -> Vec<(usize, String)> {
    parse(text).terms().to_vec()
}

#[test]
fn text_that_names_no_column_is_free_text_as_typed() {
    for text in [
        "",
        "web",
        " web ",
        "10:30",
        "a:b",
        "nametype:a",
        "xtype:a",
        "type :a",
    ] {
        let filter = parse(text);
        assert_eq!(filter.free(), text, "{text:?}");
        assert!(filter.terms().is_empty(), "{text:?}");
    }
}

#[test]
fn a_term_names_its_column_by_header_in_any_case() {
    assert_eq!(terms("type:CNAME"), [(1, "cname".to_string())]);
    assert_eq!(terms("TYPE:a"), [(1, "a".to_string())]);
    assert_eq!(terms("ttl (seconds):300"), [(3, "300".to_string())]);
    assert_eq!(
        terms("value/route traffic to:elb"),
        [(2, "elb".to_string())]
    );
    assert_eq!(parse("type:a").free(), "");
}

#[test]
fn the_longest_header_wins_and_its_words_start_no_term() {
    // `Record name` holds `name`, which is a header too.
    assert_eq!(terms("record name:www"), [(0, "www".to_string())]);
    assert_eq!(terms("name:www"), [(4, "www".to_string())]);
}

#[test]
fn a_value_runs_to_the_next_term_and_may_hold_spaces() {
    assert_eq!(
        terms("type:a record name:www api"),
        [(1, "a".to_string()), (0, "www api".to_string())]
    );
    // A colon inside a value starts no term unless a header precedes it.
    assert_eq!(
        terms("arn:arn:aws:route53:::hostedzone/Z1"),
        [(5, "arn:aws:route53:::hostedzone/z1".to_string())]
    );
    assert_eq!(terms("type:a:b"), [(1, "a:b".to_string())]);
}

#[test]
fn free_text_comes_before_the_first_term() {
    let filter = parse("  web  type:a");
    assert_eq!(filter.free(), "web");
    assert_eq!(filter.terms(), [(1, "a".to_string())]);
}

#[test]
fn terms_hold_together_and_an_empty_value_holds_for_every_row() {
    let cells = |column: &usize| match column {
        0 => "www.Example.com".to_string(),
        1 => "CNAME".to_string(),
        _ => String::new(),
    };
    assert!(parse("type:cname").holds(cells));
    assert!(parse("type:nam record name:EXAMPLE").holds(cells));
    assert!(!parse("type:cname record name:api").holds(cells));
    assert!(parse("type:").holds(cells), "typed so far");
    assert!(parse("type: ").holds(cells));
    assert!(
        parse("web").holds(cells),
        "free text is the table's to match"
    );

    let rows = ["A", "CNAME", "AAAA"];
    let mut kept: Vec<&str> = rows.to_vec();
    parse("type:a").retain(&mut kept, |row, _| row.to_string());
    assert_eq!(kept, ["A", "CNAME", "AAAA"], "each holds an a");
    parse("type:aa").retain(&mut kept, |row, _| row.to_string());
    assert_eq!(kept, ["AAAA"]);
}

#[test]
fn non_ascii_text_keeps_its_positions() {
    let columns = [(0usize, "Größe"), (1, "Name")];
    let filter = ColumnFilter::parse("ÄÖ größe:ÜBER name:x", columns);
    assert_eq!(filter.free(), "ÄÖ");
    assert_eq!(
        filter.terms(),
        [(0, "über".to_string()), (1, "x".to_string())]
    );
}
