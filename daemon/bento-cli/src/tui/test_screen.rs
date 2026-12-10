//! Reading a rendered test buffer back as text, so tests can assert on what
//! is actually painted.

use ratatui::buffer::Buffer;

/// The symbols of `columns` on line `y`, joined into one string.
pub(crate) fn row(buffer: &Buffer, y: u16, columns: std::ops::Range<u16>) -> String {
    let mut line = String::new();
    for x in columns {
        line.push_str(buffer[(x, y)].symbol());
    }
    line
}

/// The first `height` lines of `width` columns, one string each.
pub(crate) fn lines(buffer: &Buffer, width: u16, height: u16) -> Vec<String> {
    let mut lines = Vec::new();
    for y in 0..height {
        lines.push(row(buffer, y, 0..width));
    }
    lines
}
