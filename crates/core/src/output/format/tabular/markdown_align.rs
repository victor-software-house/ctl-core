//! Deterministic column-aligned GFM pipe-table rendering for
//! [`MarkdownTableStyle::Aligned`](super::markdown::MarkdownTableStyle::Aligned).

use ctl_text::text_width;

use super::markdown::render_table_cell;
use super::{Buffer, FIELDS_HEADER, Source};
use crate::document::{Fields, Table};

/// Minimum divider width for left-aligned (`---`) columns.
const MIN_LEFT_WIDTH: usize = 3;

/// Minimum divider width for right-aligned (`---:`) numeric columns.
const MIN_RIGHT_WIDTH: usize = 4;

/// Column alignment in a GFM pipe table.
#[derive(Clone, Copy, Eq, PartialEq)]
enum ColumnAlign {
    Left,
    Right,
}

/// Render a complete [`Table`] as a vertically aligned GFM pipe table.
pub(super) fn write_aligned_table(table: &Table, out: &mut Buffer) {
    let width = table.width();
    if width == 0 {
        return;
    }
    let aligns: Vec<ColumnAlign> = (0..width)
        .map(|index| {
            if table.is_numeric_column(index) {
                ColumnAlign::Right
            } else {
                ColumnAlign::Left
            }
        })
        .collect();
    let header: Vec<String> = (0..width)
        .map(|index| {
            table.headers().get(index).map_or_else(String::new, |cell| {
                render_table_cell(Source::Text(cell), None)
            })
        })
        .collect();
    let rows: Vec<Vec<String>> = table
        .rows()
        .iter()
        .map(|row| {
            (0..width)
                .map(|index| {
                    let role = table.cell_role_for(index);
                    row.get(index).map_or_else(String::new, |cell| {
                        render_table_cell(Source::Text(cell), role)
                    })
                })
                .collect()
        })
        .collect();
    write_aligned_grid(&header, &rows, &aligns, out);
}

/// Render a complete [`Fields`] block as a vertically aligned two-column GFM
/// pipe table.
pub(super) fn write_aligned_fields(fields: &Fields, out: &mut Buffer) {
    let [label_hdr, value_hdr] = FIELDS_HEADER;
    let header = [label_hdr.to_owned(), value_hdr.to_owned()];
    let rows: Vec<Vec<String>> = fields
        .rows()
        .iter()
        .map(|(label, value)| {
            vec![
                render_table_cell(Source::Text(label), None),
                render_table_cell(Source::Text(value), None),
            ]
        })
        .collect();
    write_aligned_grid(&header, &rows, &[ColumnAlign::Left, ColumnAlign::Left], out);
}

fn write_aligned_grid(
    header: &[String],
    rows: &[Vec<String>],
    aligns: &[ColumnAlign],
    out: &mut Buffer,
) {
    let mut widths: Vec<usize> = aligns
        .iter()
        .enumerate()
        .map(|(index, align)| {
            let floor = match align {
                ColumnAlign::Left => MIN_LEFT_WIDTH,
                ColumnAlign::Right => MIN_RIGHT_WIDTH,
            };
            let hdr_width = header
                .get(index)
                .map_or(0, |cell| usize::from(text_width(cell)));
            floor.max(hdr_width)
        })
        .collect();

    for row in rows {
        for (cell, col_width) in row.iter().zip(widths.iter_mut()) {
            let cell_width = usize::from(text_width(cell));
            *col_width = (*col_width).max(cell_width);
        }
    }

    write_padded_row(header, &widths, aligns, out);
    write_divider_row(&widths, aligns, out);
    for row in rows {
        write_padded_row(row, &widths, aligns, out);
    }
}

fn write_padded_row(cells: &[String], widths: &[usize], aligns: &[ColumnAlign], out: &mut Buffer) {
    out.push('|');
    for ((cell, &target), &align) in cells.iter().zip(widths).zip(aligns) {
        let cell_width = usize::from(text_width(cell));
        let pad = target.saturating_sub(cell_width);
        out.push(' ');
        match align {
            ColumnAlign::Left => {
                out.push_str(cell);
                out.repeat(' ', pad);
            }
            ColumnAlign::Right => {
                out.repeat(' ', pad);
                out.push_str(cell);
            }
        }
        out.push_str(" |");
    }
    out.push('\n');
}

fn write_divider_row(widths: &[usize], aligns: &[ColumnAlign], out: &mut Buffer) {
    out.push('|');
    for (&target, &align) in widths.iter().zip(aligns) {
        out.push(' ');
        match align {
            ColumnAlign::Left => out.repeat('-', target),
            ColumnAlign::Right => {
                out.repeat('-', target.saturating_sub(1));
                out.push(':');
            }
        }
        out.push_str(" |");
    }
    out.push('\n');
}
