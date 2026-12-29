# layout Specification

## Purpose

What every widget of the rendering engine guarantees about the
width of what it draws.
This also covers how a table chooses its column widths, aligns its cells and
fits a narrow terminal.

## Requirements

### Requirement: A widget reports its narrowest and widest width

Every widget SHALL report, without drawing, the narrowest width it can be
drawn at without breaking a unit it keeps whole, and its natural width.

#### Scenario: A record

- **WHEN** a record with the keys `ledger` and `active` and the values `tasks.yaml` and `QCTL-014` is measured
- **THEN** its widest width is 18 cells, the longest key plus two spaces plus the longest value

### Requirement: A widget fits the width it is given

Every widget SHALL draw no line wider than the width it is given, except a
line that holds a word kept whole.
That line SHALL be wider only by that word.

#### Scenario: Random content

- **WHEN** any widget renders any text at any width from 1 to 200
- **THEN** every line obeys the rule, as the property tests check

### Requirement: Rendering is deterministic

The engine SHALL produce the same bytes for the same document, width and
colour decision.

#### Scenario: Two renders

- **WHEN** the same document renders twice at width 80 with colour off
- **THEN** both outputs are byte-identical

### Requirement: A table that fits takes its natural widths

When the natural widths of a table's columns, with its frame, fit the width,
the table SHALL give each column its natural width.

#### Scenario: Short rows

- **WHEN** a header-rule list of three rows whose widest line is 50 cells renders at width 80
- **THEN** the list is 50 cells wide

### Requirement: A table shrinks its widest wrappable column first

When a table does not fit, it SHALL shrink the widest wrappable column toward
the next widest, repeating until the table fits.
It SHALL NOT shrink a column below its narrowest width in this step.

#### Scenario: One long title

- **WHEN** a list with an id column of 8 cells and a title column of 70 cells renders at width 40
- **THEN** the id column keeps 8 cells and the title wraps

### Requirement: A wrapped column narrows to its widest line

After it renders the cells, a table SHALL narrow each column to its widest
rendered line, and SHALL NOT widen a column in this step.

#### Scenario: A title that wraps short of its width

- **WHEN** a grid list renders at width 40 with an id column of 8 cells. The title is eight 7-letter words and one 6-letter word
- **THEN** the title column is 23 cells, its widest wrapped line, and the grid is 38 cells wide

### Requirement: Ellipsis columns give way before words break

When the narrowest widths still do not fit, a table SHALL shrink ellipsis and fold columns down to their floor.
It SHALL do so before a keep-words column runs past the width.

#### Scenario: An ellipsis title

- **WHEN** an unframed list with a keep-words path column of 30 cells and an ellipsis title column renders at width 40
- **THEN** the path stays whole, the title column is at least 8 cells, and each title that does not fit ends in `…`

### Requirement: A framed table folds instead of overflowing

A table with an outer frame SHALL fold a word wider than its column, so the frame stays aligned.
It SHALL NOT fold a column below its floor.
Under the `wrap` table fit, a framed table that cannot fit at its floors SHALL keep its grid at its floors and run past the width.

#### Scenario: A URL in a grid

- **WHEN** a grid list holds a 60-cell URL and renders at width 40
- **THEN** every line of the grid is at most 40 cells wide

#### Scenario: Six paths in a grid

- **WHEN** a grid list of six columns of 30-cell paths renders at width 40
- **THEN** no column folds below 8 cells, and the rows render as stacked records

### Requirement: A numeric column aligns right

A table SHALL align every cell of a column marked numeric to the right,
headers included.

#### Scenario: Ages

- **WHEN** a list with a numeric `age` column holds `3` and `120`
- **THEN** the `3` ends in the same cell as the `120`

### Requirement: A narrow table stacks

A table with a stacking threshold SHALL render each row as indented label and
description lines when the width is below the threshold.
A table does this today.

#### Scenario: Help at width 40

- **WHEN** a help table stacked below 64 renders at width 40
- **THEN** each flag prints on its own line, indented by 2, with its description below, indented by 4

### Requirement: No column narrows below its floor

When the floor setting is above 0, a column's floor SHALL be its header width or the floor setting, 8 cells by default, whichever is larger, and no more than its natural width.
When the floor setting is 0, every column's floor SHALL be 0.
A table SHALL NOT render a column narrower than its floor.

#### Scenario: A wide list at 80 columns

- **WHEN** a grid list of six columns, each with 30-cell values and a 4-cell header, renders at width 80
- **THEN** no column is narrower than 8 cells

#### Scenario: A short column keeps its width

- **WHEN** a column's widest cell and header are 3 cells
- **THEN** the column is 3 cells wide

### Requirement: A table that cannot fit at its floors stacks

When a table's floors and frame do not fit the width, the table SHALL draw each row as a record.
A record SHALL show the first column's value as its title, then one header and value line per other column.
A blank line SHALL separate the records.

A table with no headers SHALL stack each row as its first cell over the others.
A table with a `stacked_below` threshold SHALL keep that threshold's form.

#### Scenario: Six columns at width 40

- **WHEN** a list with six 8-cell floors renders at width 40 in a grid
- **THEN** each row renders as a record whose lines name each other column's header

#### Scenario: A headerless table

- **WHEN** a headerless table of six 8-cell-floor columns renders at width 40
- **THEN** each row prints its first cell indented by 2 and the other cells below it, indented by 4

#### Scenario: Help keeps its threshold

- **WHEN** a help table stacked below 64 renders at width 40
- **THEN** each flag prints on its own line, indented by 2, with its description below, indented by 4

### Requirement: A table with no rows draws its grid

A table with no rows SHALL draw its grid, header only, and SHALL NOT stack.

#### Scenario: A table with no rows

- **WHEN** a table with headers and no rows renders at a width where its floors do not fit
- **THEN** it draws its grid, header only, and never stacks

### Requirement: A table supports configurable width balance and per-column shares

`Table::width_balance` SHALL choose between `WidthBalance::Compact` (the
default, which minimizes total wrapped table height within the available width,
then wrapped cell lines and ellipsis truncation), `WidthBalance::WidestFirst`,
and `WidthBalance::Proportional`, and `Column::share` SHALL set a column's
relative positive integer weight (default `1`) when columns narrow to fit
available width.

#### Scenario: Compact width balance minimizes wrapped table height

- **WHEN** a narrow table has one pipe-separated choice column beside a multi-row description column at width 80 under `WidthBalance::Compact`
- **THEN** the choice column wraps cleanly after `|` instead of monopolizing width, minimizing total table height and preserving readable description width

#### Scenario: Weighted column shares

- **WHEN** a two-column table gives column 0 share `1` and column 1 share `3` and narrows to 40 content cells
- **THEN** column 0 receives 10 cells and column 1 receives 30 cells, clamped to each column's limit and natural width

#### Scenario: Proportional width balance

- **WHEN** a table with unequal shrinkable columns renders under `WidthBalance::Proportional`
- **THEN** available width above column limits is distributed in proportion to each column's weighted flexible range `(natural - limit) * share`

### Requirement: A table supports an optional wrapped body cell line cap

By default every wrapped cell SHALL render all its lines without cutting. When
`Table::max_cell_lines` is set to `Some(limit)`, any body cell that wraps past
`limit` lines SHALL keep `limit` lines and end the last kept line with `…`
fitting inside the column width, while header cells stay intact.

#### Scenario: Capped body cell keeps header intact

- **WHEN** a table sets `max_cell_lines(Some(2))` and a body cell wraps to 4 lines
- **THEN** the body cell renders 2 lines ending with `…` inside the column width and the header row stays uncut
