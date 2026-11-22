//! The tools a canvas agent edits its canvas with. The canvas page runs them
//! against its own document, so these are declarations only.

use serde_json::{json, Value};

fn tool(name: &str, description: &str, parameters: Value) -> Value {
    json!({
        "type": "function",
        "function": { "name": name, "description": description, "parameters": parameters }
    })
}

/// The canvas palette; the page's `CARD_COLORS` in `features/canvas/lib/canvas.ts`.
const COLORS: [&str; 7] = [
    "accent", "red", "orange", "yellow", "green", "blue", "purple",
];

fn color(description: &str, with_none: bool) -> Value {
    let mut names: Vec<&str> = COLORS.to_vec();
    if with_none {
        names.push("none");
    }
    json!({ "type": "string", "enum": names, "description": description })
}

fn ids(description: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": description })
}

pub fn definitions() -> Vec<Value> {
    vec![
        tool(
            "read_canvas",
            "List the canvas: every card's id, kind, title (first line), position and size as \
             shown and colour, the frames, the arrows, the selected cards and the visible \
             area. Coordinates are canvas pixels; x grows right, y grows down.",
            json!({ "type": "object", "properties": {} }),
        ),
        tool(
            "read_cards",
            "Return the full text of cards: Markdown for notes, the HTML source for HTML cards, \
             for a deck its name and its slides' text, highlights and notes, as many slides as \
             fit (next_slide says where read_slides goes on), and for a table each sheet's \
             name, row count, column letters, header and rows, as many rows as fit (a sheet's \
             next_row says where read_rows goes on in that sheet).",
            json!({
                "type": "object",
                "properties": { "ids": ids("Card ids, at most 20.") },
                "required": ["ids"]
            }),
        ),
        tool(
            "create_cards",
            "Add cards. A note holds Markdown and is as tall as its text. An HTML card holds a \
             complete HTML page that runs in a sandbox: inline all CSS and JavaScript, no \
             network, no storage, no popups; it should fill its width and height. Without x \
             and y a card is placed in free space near the visible area, or beside the card \
             named in `near`. Cards given x and y keep their rows and columns but spread to \
             their real sizes and move clear of other cards as a group. The result gives each \
             card's final x, y, w and h, and marks the ones moved from where they were asked.",
            json!({
                "type": "object",
                "properties": {
                    "cards": {
                        "type": "array",
                        "description": "At most 30 cards.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "kind": { "type": "string", "enum": ["note", "html"] },
                                "text": { "type": "string", "description": "Markdown, or the HTML page." },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "w": { "type": "number", "description": "Width; notes default to 280, HTML to 480." },
                                "h": { "type": "number", "description": "HTML cards only; defaults to 320. A note's height follows its text." },
                                "near": { "type": "string", "description": "Place beside this card id." },
                                "color": color("A tint for the card; leave it out for a plain card.", false)
                            },
                            "required": ["text"]
                        }
                    }
                },
                "required": ["cards"]
            }),
        ),
        tool(
            "update_cards",
            "Change cards: replace their text, move them, or resize them. Omitted fields stay. \
             A card moved onto others slides to the nearest clear spot, and a card that grows \
             pushes the cards below it down; the result lists every card that moved. A note \
             stays Markdown and an HTML card stays HTML; to show notes as a chart or other \
             page, create an HTML card beside them instead.",
            json!({
                "type": "object",
                "properties": {
                    "cards": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "string" },
                                "text": { "type": "string" },
                                "x": { "type": "number" },
                                "y": { "type": "number" },
                                "w": { "type": "number" },
                                "h": { "type": "number" },
                                "color": color("A tint, or none to take it off.", true)
                            },
                            "required": ["id"]
                        }
                    }
                },
                "required": ["cards"]
            }),
        ),
        tool(
            "delete_cards",
            "Remove cards and the arrows touching them. The user can undo it.",
            json!({
                "type": "object",
                "properties": { "ids": ids("Card ids.") },
                "required": ["ids"]
            }),
        ),
        tool(
            "connect_cards",
            "Draw arrows between cards, from the first card to the second, with an optional \
             label, heads and line. Joining cards already joined restyles their arrow.",
            json!({
                "type": "object",
                "properties": {
                    "links": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "from": { "type": "string" },
                                "to": { "type": "string" },
                                "label": {
                                    "type": "string",
                                    "description": "A few words on the arrow, such as causes or depends on."
                                },
                                "heads": {
                                    "type": "string",
                                    "enum": ["end", "both", "none"],
                                    "description": "end (the default) points at `to`; both points both ways; none is a plain line."
                                },
                                "shape": { "type": "string", "enum": ["curved", "straight"], "description": "curved by default." }
                            },
                            "required": ["from", "to"]
                        }
                    }
                },
                "required": ["links"]
            }),
        ),
        tool(
            "frame_cards",
            "Put a titled frame around cards, to group a section of the canvas.",
            json!({
                "type": "object",
                "properties": {
                    "ids": ids("The cards to frame."),
                    "title": { "type": "string" },
                    "color": color("A tint for the frame; leave it out for a plain one.", false)
                },
                "required": ["ids", "title"]
            }),
        ),
        tool(
            "read_slides",
            "Read slides of a deck: each slide's number, its text, its highlights (the text \
             the user highlighted) and its notes. A long deck comes in parts; next_slide says \
             where to go on. A slide without text is a picture Wis cannot read.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The deck card." },
                    "from": { "type": "integer", "description": "The first slide, counting from 1." },
                    "to": { "type": "integer", "description": "The last slide; the end of the deck if left out." }
                },
                "required": ["id"]
            }),
        ),
        tool(
            "edit_slide_notes",
            "Write into the notes of a deck's slides, which hold Markdown. For each slide, \
             notes replaces the notes (empty clears them), quote adds words copied exactly from \
             the slide's text as a Markdown quote, and add appends Markdown, in that order. A \
             quote the slide does not say is refused. The slides themselves cannot change.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The deck card." },
                    "slides": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "slide": { "type": "integer", "description": "The slide's number, counting from 1." },
                                "notes": { "type": "string", "description": "New notes in place of the old." },
                                "quote": { "type": "string", "description": "Words from the slide's text." },
                                "add": { "type": "string", "description": "Markdown to add after the notes." }
                            },
                            "required": ["slide"]
                        }
                    }
                },
                "required": ["id", "slides"]
            }),
        ),
        tool(
            "read_rows",
            "Read rows of a table's sheet, keyed by the row numbers the card shows, with the \
             sheet's header; empty rows are left out. A cell is a number, text, null when \
             empty, or [value, shown] for a number the file formats; a row too long for one \
             read has its long cells cut, ending in …. A long sheet comes in parts; next_row \
             says where to go on. file_row_count, when given, counts the whole file; the card \
             holds only row_count rows. The cells cannot change.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The table card." },
                    "sheet": { "type": "integer", "description": "The sheet, counting from 1; the one shown if left out." },
                    "from": { "type": "integer", "description": "The first row, by its number; the sheet's first (under any header) if left out. Numbers past the sheet's ends are clamped." },
                    "to": { "type": "integer", "description": "The last row; the end of the sheet if left out." }
                },
                "required": ["id"]
            }),
        ),
        tool(
            "query_table",
            "Answer questions about a table's sheet without reading every row: keep the rows \
             that pass every filter, sort them by a column, add up columns and group the rows \
             by one column's values. It starts from all the rows the card holds, whatever the \
             user's own sort and filters on the card; empty rows are left out and matching \
             counts the rows that pass. file_row_count, when given, counts the whole file, so \
             answers cover only row_count rows. A column is its letter or its header's text. \
             stats gives, by column letter, each column's count of filled cells, then the sum, \
             average, min and max of its numbers, written as the column writes them (dates, \
             times and mixed formats get no sum or average). rows lists the matching rows in \
             order as [row, cells] pairs, by the row numbers the card shows, as many as fit or \
             up to limit, and more_rows counts the rest; with stats, rows are listed only when \
             limit is given. With group_by, groups take the place of rows: each value of that \
             column (case ignored, null for empty cells) in the order first met, with its row \
             count and stats, as many as fit or up to limit; more_groups counts those left out.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "The table card." },
                    "sheet": { "type": "integer", "description": "The sheet, counting from 1; the one shown if left out." },
                    "filters": {
                        "type": "array",
                        "description": "At most 20, all of which a row must pass.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "column": { "type": "string", "description": "A column's letter, or its header's text." },
                                "test": {
                                    "type": "string",
                                    "enum": ["contains", "is", "=", "!=", "<", "<=", ">", ">=", "between", "empty", "filled"],
                                    "description": "contains and is compare text, ignoring case; the signs and between compare numbers, a formatted cell by its value, and != also keeps cells without a number; empty and filled need nothing more."
                                },
                                "text": { "type": "string", "description": "For contains and is." },
                                "value": { "type": "number", "description": "For the signs and between: a number; for a formatted cell (a date, percentage or amount) the value in its [value, shown], such as 0.15 for 15%." },
                                "to": { "type": "number", "description": "For between: the other end." }
                            },
                            "required": ["column", "test"]
                        }
                    },
                    "sort": {
                        "type": "object",
                        "properties": {
                            "column": { "type": "string" },
                            "down": { "type": "boolean", "description": "Largest or Z first." }
                        },
                        "required": ["column"]
                    },
                    "stats": { "type": "array", "items": { "type": "string" }, "description": "Columns to add up, at most 20." },
                    "group_by": { "type": "string", "description": "A column whose values group the rows." },
                    "limit": { "type": "integer", "description": "The most rows to list, or groups when grouping; 0 lists none." }
                },
                "required": ["id"]
            }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool<'a>(tools: &'a [Value], name: &str) -> &'a Value {
        tools
            .iter()
            .find(|t| t["function"]["name"] == name)
            .expect("tool")
    }

    #[test]
    fn cards_and_frames_offer_the_palette_and_updates_can_clear_it() {
        let tools = definitions();
        let card = &tool(&tools, "create_cards")["function"]["parameters"]["properties"]["cards"]
            ["items"]["properties"]["color"]["enum"];
        let update = &tool(&tools, "update_cards")["function"]["parameters"]["properties"]["cards"]
            ["items"]["properties"]["color"]["enum"];
        let frame =
            &tool(&tools, "frame_cards")["function"]["parameters"]["properties"]["color"]["enum"];
        assert_eq!(card, &json!(COLORS));
        assert_eq!(frame, &json!(COLORS));
        assert_eq!(update.as_array().unwrap().last().unwrap(), "none");
        assert_eq!(update.as_array().unwrap().len(), COLORS.len() + 1);
    }

    #[test]
    fn arrows_offer_a_label_heads_and_a_line() {
        let tools = definitions();
        let link = &tool(&tools, "connect_cards")["function"]["parameters"]["properties"]["links"]
            ["items"]["properties"];
        assert_eq!(link["label"]["type"], "string");
        assert_eq!(link["heads"]["enum"], json!(["end", "both", "none"]));
        assert_eq!(link["shape"]["enum"], json!(["curved", "straight"]));
    }

    #[test]
    fn slides_are_read_and_their_notes_written_by_deck_and_number() {
        let tools = definitions();
        let read = &tool(&tools, "read_slides")["function"]["parameters"];
        assert_eq!(read["required"], json!(["id"]));
        assert_eq!(read["properties"]["from"]["type"], "integer");
        let edit = &tool(&tools, "edit_slide_notes")["function"]["parameters"];
        assert_eq!(edit["required"], json!(["id", "slides"]));
        let slide = &edit["properties"]["slides"]["items"];
        assert_eq!(slide["required"], json!(["slide"]));
        for field in ["quote", "add", "notes"] {
            assert_eq!(slide["properties"][field]["type"], "string", "{field}");
        }
    }

    #[test]
    fn rows_are_read_by_table_sheet_and_number() {
        let tools = definitions();
        let read = &tool(&tools, "read_rows")["function"]["parameters"];
        assert_eq!(read["required"], json!(["id"]));
        let fields: Vec<&String> = read["properties"].as_object().unwrap().keys().collect();
        assert_eq!(fields, ["from", "id", "sheet", "to"]);
        assert_eq!(read["properties"]["id"]["type"], "string");
        for field in ["sheet", "from", "to"] {
            assert_eq!(read["properties"][field]["type"], "integer", "{field}");
        }
    }

    #[test]
    fn tables_are_queried_by_filters_sort_stats_and_group() {
        let tools = definitions();
        let query = &tool(&tools, "query_table")["function"]["parameters"];
        assert_eq!(query["required"], json!(["id"]));
        let fields: Vec<&String> = query["properties"].as_object().unwrap().keys().collect();
        assert_eq!(
            fields,
            ["filters", "group_by", "id", "limit", "sheet", "sort", "stats"]
        );
        let filter = &query["properties"]["filters"]["items"];
        assert_eq!(filter["required"], json!(["column", "test"]));
        assert_eq!(
            filter["properties"]["test"]["enum"],
            json!([
                "contains", "is", "=", "!=", "<", "<=", ">", ">=", "between", "empty", "filled"
            ])
        );
        assert_eq!(filter["properties"]["text"]["type"], "string");
        for field in ["value", "to"] {
            assert_eq!(filter["properties"][field]["type"], "number", "{field}");
        }
        let sort = &query["properties"]["sort"];
        assert_eq!(sort["required"], json!(["column"]));
        assert_eq!(sort["properties"]["down"]["type"], "boolean");
        assert_eq!(query["properties"]["stats"]["items"]["type"], "string");
        assert_eq!(query["properties"]["group_by"]["type"], "string");
        for field in ["sheet", "limit"] {
            assert_eq!(query["properties"][field]["type"], "integer", "{field}");
        }
    }
}
