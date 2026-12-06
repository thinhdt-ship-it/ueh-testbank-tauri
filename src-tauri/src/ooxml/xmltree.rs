use roxmltree::Node;

pub const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn is_w(node: Node, local_name: &str) -> bool {
    node.is_element() && node.tag_name().name() == local_name && node.tag_name().namespace() == Some(W_NS)
}

/// Word content controls (Rich Text / Repeating Section / Drop-Down List) wrap a `<w:tbl>`,
/// `<w:tr>` or `<w:tc>` inside a `<w:sdt><w:sdtContent>` pair, which hides it from a plain
/// child-element scan. These walkers unwrap that layer, mirroring the C# OpenXmlTableHelper.
pub fn find_tables<'a, 'input>(container: Node<'a, 'input>) -> Vec<Node<'a, 'input>> {
    let mut out = Vec::new();
    collect(container, "tbl", "sdt", "sdtContent", &mut out);
    out
}

pub fn find_rows<'a, 'input>(table: Node<'a, 'input>) -> Vec<Node<'a, 'input>> {
    let mut out = Vec::new();
    collect(table, "tr", "sdt", "sdtContent", &mut out);
    out
}

pub fn find_cells<'a, 'input>(row: Node<'a, 'input>) -> Vec<Node<'a, 'input>> {
    let mut out = Vec::new();
    collect(row, "tc", "sdt", "sdtContent", &mut out);
    out
}

fn collect<'a, 'input>(
    container: Node<'a, 'input>,
    target: &str,
    wrapper: &str,
    wrapper_content: &str,
    out: &mut Vec<Node<'a, 'input>>,
) {
    for child in container.children() {
        if is_w(child, target) {
            out.push(child);
        } else if is_w(child, wrapper) {
            for inner in child.children() {
                if is_w(inner, wrapper_content) {
                    collect(inner, target, wrapper, wrapper_content, out);
                }
            }
        }
    }
}

/// Joins each paragraph's text (its descendant `<w:t>` runs) with a newline between paragraphs,
/// matching `cell.Descendants<Paragraph>()` in the C# version.
pub fn cell_text(cell: Node) -> String {
    cell.descendants()
        .filter(|n| is_w(*n, "p"))
        .map(|p| {
            p.descendants()
                .filter(|n| is_w(*n, "t"))
                .map(|t| t.text().unwrap_or(""))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Question tables carry a type marker (e.g. "#MC#", "#DESC#") in the first row's first cell.
pub fn type_marker(table: Node) -> Option<String> {
    let rows = find_rows(table);
    let first_row = rows.first()?;
    let cells = find_cells(*first_row);
    let first_cell = cells.first()?;
    Some(cell_text(*first_cell).trim().to_string())
}
