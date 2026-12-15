use super::KeyPath;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Segment {
    Text(String),
    Ref(KeyPath),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Template(pub Vec<Segment>);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TemplateError {
    pub offset: usize,
    pub message: String,
}

pub fn parse_template(input: &str) -> Result<Template, TemplateError> {
    let mut segments = Vec::new();
    let mut cursor = 0;

    while let Some(relative_start) = input[cursor..].find("{{") {
        let start = cursor + relative_start;
        if let Some(text) = input.get(cursor..start).filter(|text| !text.is_empty()) {
            segments.push(Segment::Text(text.to_owned()));
        }

        let content_start = start + 2;
        let Some(relative_end) = input[content_start..].find("}}") else {
            return Err(TemplateError {
                offset: start,
                message: "reference is missing closing '}}'".to_owned(),
            });
        };
        let end = content_start + relative_end;
        let reference = input[content_start..end].trim();
        let key_path =
            KeyPath::try_from(reference.to_owned()).map_err(|message| TemplateError {
                offset: start,
                message,
            })?;
        segments.push(Segment::Ref(key_path));
        cursor = end + 2;
    }

    if let Some(text) = input.get(cursor..).filter(|text| !text.is_empty()) {
        segments.push(Segment::Text(text.to_owned()));
    }
    if segments.is_empty() {
        segments.push(Segment::Text(input.to_owned()));
    }

    Ok(Template(segments))
}
