//! Large and wide multi-column scale tests for `WidthBalance::Compact`.

use ctl_layout::{Column, Table, WidthBalance};
use ctl_text::Text;
use rstest::rstest;

use crate::common::{grid_columns, lines, widest};

fn synthetic_large_table(rows: usize, cols: usize, balance: WidthBalance) -> Table {
    const PATTERNS: [&str; 8] = [
        "[json|terminal|markdown|github|ai|sarif]",
        "Pretty-output colour policy. JSON never contains ANSI [default: auto]",
        "https://example.test/releases/0.9.0-rc.30/assets/sha256-9af3f74055616afb",
        "日本語テスト mixed ASCII + emoji ✔ width balancing across columns",
        "--allow-static-registry-token",
        "Compute the release status since the last tagged commit across packages",
        "crates/layout/src/table/widths/compact.rs:142",
        "Write staged status for `$GITHUB_OUTPUT` when set [env: APP_OUTPUT]",
    ];
    let headers: Vec<Column> = (0..cols).map(|c| Column::new(format!("c{c}"))).collect();
    let mut table = Table::new(headers).width_balance(balance);
    for row_index in 0..rows {
        let cells: Vec<Text> = (0..cols)
            .map(|col_index| {
                let sample = PATTERNS[(row_index + col_index * 3) % PATTERNS.len()];
                Text::plain(format!("r{row_index:04} {sample}"))
            })
            .collect();
        table = table.row(cells);
    }
    table
}

fn adversarial_prose_table(rows: usize, cols: usize, balance: WidthBalance) -> Table {
    let headers: Vec<Column> = (0..cols).map(|c| Column::new(format!("col-{c}"))).collect();
    let mut table = Table::new(headers).width_balance(balance);
    for row_index in 0..rows {
        let cells: Vec<Text> = (0..cols)
            .map(|col_index| {
                let w1 = "a".repeat(3 + ((row_index * 7 + col_index * 3) % 11));
                let w2 = "b".repeat(4 + ((row_index * 5 + col_index * 11) % 13));
                let w3 = "c".repeat(5 + ((row_index * 13 + col_index * 7) % 15));
                let w4 = "d".repeat(3 + ((row_index * 3 + col_index * 17) % 9));
                let w5 = "e".repeat(4 + ((row_index * 11 + col_index * 5) % 12));
                Text::plain(format!("{w1} {w2} {w3} {w4} {w5} {w2} {w1} {w4}"))
            })
            .collect();
        table = table.row(cells);
    }
    table
}

#[rstest]
#[case::wide_8col_500r(500, 8, 120)]
#[case::huge_10col_2000r(2_000, 10, 140)]
#[case::monster_12col_5000r(5_000, 12, 160)]
fn compact_balance_handles_huge_multi_column_tables(
    #[case] rows: usize,
    #[case] cols: usize,
    #[case] width: u16,
) {
    let table = synthetic_large_table(rows, cols, WidthBalance::Compact);
    let rendered = lines(&table, width);
    assert!(widest(&rendered) <= usize::from(width));
    assert!(rendered.len() >= rows + 4);
    assert_eq!(grid_columns(&rendered).len(), cols);
    assert!(
        rendered.iter().all(|line| !line.contains('\u{200b}')),
        "no invisible break chars"
    );
}

#[rstest]
#[case::adversarial_8col_512r(512, 8, 160)]
#[case::adversarial_16col_512r(512, 16, 260)]
fn compact_balance_beats_widest_first_on_adversarial_dense_tables(
    #[case] rows: usize,
    #[case] cols: usize,
    #[case] width: u16,
) {
    let compact = lines(
        &adversarial_prose_table(rows, cols, WidthBalance::Compact),
        width,
    );
    let widest_first = lines(
        &adversarial_prose_table(rows, cols, WidthBalance::WidestFirst),
        width,
    );
    assert!(widest(&compact) <= usize::from(width));
    assert_eq!(grid_columns(&compact).len(), cols);
    assert!(
        compact.len() <= widest_first.len(),
        "compact ({}) must not be taller than widest-first ({}) on clean-wrapping prose",
        compact.len(),
        widest_first.len(),
    );
}
