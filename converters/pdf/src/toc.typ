#let _acdc_toc_leader(width) = box(width: width, pdf.artifact({
  // Shape one run of dots and distribute the spare width between them.
  // Leave very short runs and the 1000-copy limit to Typst's repeat.
  let dot = measure([.]).width
  let count = if dot > 0pt { calc.floor(width / dot) } else { 0 }
  if count >= 2 and count <= 1000 {
    let gap = (width - count * dot) / (count - 1)
    text(kerning: false, ligatures: false, tracking: gap, "." * count)
  } else {
    repeat[.]
  }
}))
#let _acdc_toc(rows, wrapped: 0) = layout(region => {
  // On the first pass there are no destinations for page numbers yet.
  // Reserve one line per entry and a second line for long titles so the
  // following pages start close to their final positions. With the
  // default article theme the 24th row starts a second page.
  if query(here()).len() > 0 {
    let width = region.width
    for entry in rows {
      link(entry.label, {
        let indent = entry.depth * 1.25em
        let body = entry.body
        let number = counter(page).display(at: entry.label)
        // Measure at the width the grid gives an automatic column, after
        // reserving the two half-em gutters. A narrow page can force both
        // columns to shrink. Leave that case and rich titles to the grid.
        let row = if entry.at("simple", default: true) {
          let available = width - (indent + 1em).to-absolute()
          let page = measure(number)
          if available > 2 * page.width {
            let title = measure(body, width: available)
            let room = available - page.width
            (title: title, page: page, room: room, space: room - title.width)
          }
        }
        if row != none and row.title.height <= row.page.height and row.space > (1em).to-absolute() {
          block(width: 100%, inset: (left: indent), breakable: false, {
            // Match the grid's top alignment for shorter titles such as inline code.
            let short = row.title.height < row.page.height
            set box(baseline: top) if short
            // Isolate bidirectional titles so the page number stays at the edge.
            box(body)
            h(0.5em)
            _acdc_toc_leader(row.space)
            h(0.5em)
            if short { box(number) } else { number }
          })
        } else {
          // Reuse both measurements on wrapped rows. The middle column can
          // still fit a few dots when the title breaks at a word boundary.
          let columns = if row == none { (auto, 1fr, auto) } else {
            (calc.min(row.title.width, row.room), 1fr, row.page.width)
          }
          pad(left: indent, grid(
            columns: columns,
            column-gutter: 0.5em,
            body, repeat[.], number,
          ))
        }
      })
    }
  } else if rows.len() >= 24 {
    block[0] * (rows.len() - wrapped)
    if wrapped > 0 { block[0 #linebreak() 0] * wrapped }
  }
})
