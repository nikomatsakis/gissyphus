use pulldown_cmark::{Event, Parser, Tag, TagEnd};

/// An action link extracted from markdown.
#[derive(Debug, Clone)]
pub struct ActionLink {
    pub label: String,
    pub action: String,
}

/// Parse markdown and extract action: links.
pub fn extract_action_links(markdown: &str) -> Vec<ActionLink> {
    let parser = Parser::new(markdown);
    let mut links = Vec::new();
    let mut current_url: Option<String> = None;
    let mut current_label = String::new();

    for event in parser {
        match event {
            Event::Start(Tag::Link { dest_url, .. }) => {
                if let Some(action) = dest_url.strip_prefix("action:") {
                    current_url = Some(action.to_string());
                    current_label.clear();
                }
            }
            Event::Text(text) if current_url.is_some() => {
                current_label.push_str(&text);
            }
            Event::End(TagEnd::Link) => {
                if let Some(action) = current_url.take() {
                    links.push(ActionLink {
                        label: current_label.clone(),
                        action,
                    });
                    current_label.clear();
                }
            }
            _ => {}
        }
    }

    links
}
