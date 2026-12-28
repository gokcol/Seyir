//! Adobe XMP Dublin Core properties stored as RDF/XML.
pub(super) mod sync;
use super::EditableMetadata;
use roxmltree::{Document, Node};
use std::ops::Range;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
const EMPTY_PACKET: &[u8] = b"<x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'></rdf:RDF></x:xmpmeta>";

#[derive(Clone, Copy)]
enum Kind {
    Alternate,
    List(&'static str),
}
const FIELDS: [(&str, Kind); 5] = [
    ("title", Kind::Alternate),
    ("description", Kind::Alternate),
    ("creator", Kind::List("Seq")),
    ("rights", Kind::Alternate),
    ("subject", Kind::List("Bag")),
];

fn text(packet: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(packet)
        .map(|value| value.trim_end_matches('\0'))
        .map_err(|_| "This image has non-UTF-8 XMP metadata. It is read-only.".into())
}

fn parse(xml: &str) -> Result<Document<'_>, String> {
    Document::parse(xml)
        .map_err(|_| "The embedded XMP packet is malformed. It is read-only.".into())
}

// XMP can carry its own base64 preview independently of the EXIF thumbnail.
// Use XML names, not prefixes, and remove whole properties including nested data.
pub(super) fn without_previews(packet: &[u8]) -> Result<Vec<u8>, String> {
    let xml = text(packet)?;
    let doc = parse(xml)?;
    let preview = |ns: Option<&str>, name: &str| {
        ns.is_some_and(|uri| uri.starts_with("http://ns.adobe.com/xap/1.0/g/img"))
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "thumbnails"
                    | "thumbnail"
                    | "thumbnailimage"
                    | "preview"
                    | "previewimage"
                    | "jpgfromraw"
            )
    };
    let mut clean = String::with_capacity(xml.len());
    let mut cursor = 0;
    for node in doc.descendants().filter(Node::is_element) {
        if node.range().start < cursor {
            continue;
        }
        let tag = node.tag_name();
        if preview(tag.namespace(), tag.name()) {
            clean.push_str(&xml[cursor..node.range().start]);
            cursor = node.range().end;
            continue;
        }
        for attr in node
            .attributes()
            .filter(|a| preview(a.namespace(), a.name()))
        {
            clean.push_str(&xml[cursor..attr.range().start]);
            cursor = attr.range().end;
        }
    }
    if cursor == 0 {
        return Ok(packet.to_vec());
    }
    clean.push_str(&xml[cursor..]);
    parse(&clean)?;
    Ok(clean.into_bytes())
}

fn root<'a, 'input>(document: &'a Document<'input>) -> Result<Node<'a, 'input>, String> {
    document
        .descendants()
        .find(|node| node.has_tag_name((RDF, "RDF")))
        .ok_or_else(|| "The embedded XMP has no RDF root. It is read-only.".into())
}

fn descriptions<'a, 'input>(
    root: Node<'a, 'input>,
) -> (&'a str, impl Iterator<Item = Node<'a, 'input>> + Clone) {
    let descriptions = root
        .children()
        .filter(|node| node.has_tag_name((RDF, "Description")));
    let subject = descriptions
        .clone()
        .find(|node| node.attribute((RDF, "about")).unwrap_or("").is_empty())
        .or_else(|| descriptions.clone().next())
        .and_then(|node| node.attribute((RDF, "about")))
        .unwrap_or("");
    (
        subject,
        descriptions.filter(move |node| node.attribute((RDF, "about")).unwrap_or("") == subject),
    )
}

fn text_value(node: Node<'_, '_>) -> String {
    node.children()
        .filter(Node::is_text)
        .filter_map(|node| node.text())
        .collect()
}

fn list_members<'a, 'input>(
    node: Node<'a, 'input>,
    name: &str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children()
        .find(|child| child.has_tag_name((RDF, name)))
        .into_iter()
        .flat_map(|container| {
            container
                .children()
                .filter(|child| child.has_tag_name((RDF, "li")))
        })
}

fn value<'a, 'input: 'a>(
    descriptions: impl Iterator<Item = Node<'a, 'input>>,
    property: &str,
    kind: Kind,
) -> String {
    for desc in descriptions {
        if let Some(node) = desc
            .children()
            .find(|element| element.has_tag_name((DC, property)))
        {
            return match kind {
                Kind::Alternate => {
                    let mut items = list_members(node, "Alt");
                    items
                        .find(|entry| entry.attribute((XML, "lang")) == Some("x-default"))
                        .or_else(|| list_members(node, "Alt").next())
                        .map_or_else(|| text_value(node), text_value)
                }
                Kind::List(name) => {
                    let members: Vec<_> = list_members(node, name).map(text_value).collect();
                    if members.is_empty() {
                        text_value(node)
                    } else {
                        members.join(", ")
                    }
                }
            };
        }
        if let Some(attribute) = desc.attribute((DC, property)) {
            return attribute.into();
        }
    }
    String::new()
}

pub(super) fn read(packet: &[u8]) -> Result<EditableMetadata, String> {
    let document = parse(text(packet)?)?;
    read_document(&document)
}

/// Include XMP-only dates and location presence in the same list used for EXIF.
/// These tags can be valid even in a packet with no editable Dublin Core fields.
pub(super) fn properties(
    packet: &[u8],
    details: &mut Vec<(String, String)>,
) -> Result<EditableMetadata, String> {
    let document = parse(text(packet)?)?;
    if let Ok(values) = capture_values(&document)
        && let Some(taken) = capture_time(&values)
    {
        super::use_capture_time(details, &taken);
    }
    let (gps, location) = location_flags(&document);
    if (gps || location) && !details.iter().any(|(label, _)| label == "Location") {
        details.push((
            "Location".into(),
            if gps { "GPS" } else { "Embedded" }.into(),
        ));
    }
    read_document(&document)
}

pub(super) fn location_flags(doc: &Document<'_>) -> (bool, bool) {
    let mut gps = false;
    let mut location = false;
    for node in doc.descendants().filter(|n| n.is_element()) {
        let attrs = node.attributes().map(|a| a.name());
        for name in attrs.chain([node.tag_name().name()]) {
            gps |= name
                .get(..3)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("gps"))
                || matches!(name, "Latitude" | "Longitude");
            location |= super::privacy::packets::location(name);
        }
    }
    (gps, location)
}

pub(super) struct CaptureField {
    pub value: String,
    pub field: Range<usize>,
    pub content: Range<usize>,
}

/// Use exactly the same subject, properties and precedence for display and
/// writing. Ignore linked resources, edit history, and nested thumbnails.
pub(super) fn capture_fields(doc: &Document<'_>) -> Result<Vec<CaptureField>, String> {
    const KEYS: [&str; 3] = ["DateTimeOriginal", "DateCreated", "CreateDate"];
    const AMBIGUOUS: &str = "This metadata layout cannot be changed safely.";
    // XMP Basic's CreateDate is the date the digital resource was created.
    // A digitized print can have this date but no known capture date.
    let index = |namespace: Option<&str>, name: &str| {
        if namespace == Some(sync::XMP) && name == "CreateDate" {
            return None;
        }
        KEYS.iter().position(|key| *key == name)
    };
    let mut roots = doc.descendants().filter(|n| n.has_tag_name((RDF, "RDF")));
    let subjects = if let Some(rdf) = roots.next() {
        let (subject, group) = descriptions(rdf);
        if roots.next().is_some()
            || (!subject.is_empty()
                && rdf.children().any(|n| {
                    n.has_tag_name((RDF, "Description"))
                        && n.attribute((RDF, "about")) != Some(subject)
                }))
        {
            return Err(AMBIGUOUS.into());
        }
        group.collect::<Vec<_>>()
    } else {
        vec![doc.root_element()]
    };
    let mut fields = [None, None, None];
    let mut add = |i: usize, value: &str, field, content| -> Result<(), String> {
        if fields[i].is_some() || value.len() > 128 {
            return Err(AMBIGUOUS.into());
        }
        fields[i] = Some(CaptureField {
            value: value.to_owned(),
            field,
            content,
        });
        Ok(())
    };
    for desc in subjects {
        for attr in desc.attributes() {
            if let Some(i) = index(attr.namespace(), attr.name()) {
                add(i, attr.value(), attr.range(), attr.range_value())?;
            }
        }
        for node in desc.children().filter(|n| n.is_element()) {
            if let Some(i) = index(node.tag_name().namespace(), node.tag_name().name()) {
                let text = node
                    .first_child()
                    .filter(|n| n.is_text() && n.next_sibling().is_none())
                    .ok_or(AMBIGUOUS)?;
                add(i, text.text().ok_or(AMBIGUOUS)?, node.range(), text.range())?;
            }
        }
    }
    Ok(fields.into_iter().flatten().collect())
}

pub(super) fn capture_values(doc: &Document<'_>) -> Result<Vec<String>, String> {
    Ok(capture_fields(doc)?.into_iter().map(|d| d.value).collect())
}
pub(super) fn capture_time(values: &[String]) -> Option<String> {
    values.iter().find_map(|raw| {
        let date = super::privacy::packets::shift_xml(raw, 0).ok()?;
        Some(date[..19].replace('T', " "))
    })
}

pub(super) fn read_document(document: &Document<'_>) -> Result<EditableMetadata, String> {
    let (_, descriptions) = descriptions(root(document)?);
    let [title, description, author, copyright, keywords] =
        FIELDS.map(|(property, kind)| value(descriptions.clone(), property, kind));
    Ok(EditableMetadata {
        title,
        description,
        author,
        copyright,
        keywords,
        taken: String::new(),
    })
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

fn validate(value: &str) -> Result<(), String> {
    if value.len() > 32768 {
        return Err("Each metadata field can contain up to 32 KiB of text.".into());
    }
    if value.chars().any(|c| {
        !matches!(c, '\u{9}' | '\u{a}' | '\u{d}' | '\u{20}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
    }) {
        return Err("Metadata contains a character that XMP cannot store.".into());
    }
    Ok(())
}

fn fields(draft: &EditableMetadata) -> [&str; 5] {
    [
        &draft.title,
        &draft.description,
        &draft.author,
        &draft.copyright,
        &draft.keywords,
    ]
}

fn alternate(items: impl Iterator<Item = (String, String)>, replacement: &str) -> String {
    let mut items = items.peekable();
    let mut result = String::new();
    if !replacement.is_empty() || items.peek().is_some() {
        result.push_str(&format!(
            "<rdf:li xml:lang='x-default'>{}</rdf:li>",
            escape(replacement)
        ));
    }
    for (lang, value) in items {
        result.push_str(&format!(
            "<rdf:li xml:lang='{}'>{}</rdf:li>",
            escape(&lang),
            escape(&value)
        ));
    }
    result
}

pub(super) fn update(
    packet: Option<&[u8]>,
    original: &EditableMetadata,
    updated: &EditableMetadata,
) -> Result<String, String> {
    let xml = text(packet.unwrap_or(EMPTY_PACKET))?;
    let document = parse(xml)?;
    let rdf = root(&document)?;
    let (subject, descriptions) = descriptions(rdf);
    let mut replacements = Vec::<(Range<usize>, String)>::new();
    let mut additions = String::new();
    for ((property, kind), (previous, replacement)) in FIELDS
        .into_iter()
        .zip(fields(original).into_iter().zip(fields(updated)))
    {
        if previous == replacement {
            continue;
        }
        validate(replacement)?;
        let mut original_nodes = Vec::new();
        for desc in descriptions.clone() {
            for attr in desc
                .attributes()
                .filter(|attr| attr.namespace() == Some(DC) && attr.name() == property)
            {
                replacements.push((attr.range(), String::new()));
            }
            for node in desc
                .children()
                .filter(|node| node.has_tag_name((DC, property)))
            {
                original_nodes.push(node);
                replacements.push((node.range(), String::new()));
            }
        }
        let (container, content) = match kind {
            Kind::Alternate => {
                let translations = original_nodes
                    .into_iter()
                    .flat_map(|node| list_members(node, "Alt"))
                    .filter_map(|item| {
                        let lang = item
                            .attribute((XML, "lang"))
                            .filter(|lang| *lang != "x-default")?;
                        Some((lang.to_owned(), text_value(item)))
                    });
                ("Alt", alternate(translations, replacement))
            }
            Kind::List(name) => {
                let mut entries = String::new();
                for item in replacement
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    entries.push_str(&format!("<rdf:li>{}</rdf:li>", escape(item)));
                }
                (name, entries)
            }
        };
        if !content.is_empty() {
            additions.push_str(&format!(
                "<dc:{property}><rdf:{container}>{content}</rdf:{container}></dc:{property}>"
            ));
        }
    }
    if !additions.is_empty() {
        let description = format!(
            "<rdf:Description xmlns:rdf='{RDF}' xmlns:dc='{DC}' rdf:about='{}'>{additions}</rdf:Description>",
            escape(subject),
        );
        let range = rdf.range();
        let fragment = &xml[range.clone()];
        if let Some(end) = fragment.rfind("</") {
            let position = range.start + end;
            replacements.push((position..position, description));
        } else if fragment.ends_with("/>") {
            let qname = fragment[1..]
                .split(|c: char| c.is_whitespace() || matches!(c, '/' | '>'))
                .next()
                .ok_or_else(|| "Could not locate the XMP RDF root.".to_owned())?;
            replacements.push((
                range.end - 2..range.end,
                format!(">{description}</{qname}>"),
            ));
        } else {
            return Err("Could not locate the XMP RDF root.".into());
        }
    }
    let mut result = xml.to_owned();
    replacements.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    for (range, replacement) in replacements {
        result.replace_range(range, &replacement);
    }
    parse(&result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_place_is_reported_without_displaying_it_or_claiming_gps() {
        let packet = format!(r#"<r:RDF xmlns:r="{RDF}"><r:Description Location="Home"/></r:RDF>"#);
        let mut details = Vec::new();
        properties(packet.as_bytes(), &mut details).unwrap();
        assert_eq!(details, [("Location".into(), "Embedded".into())]);
    }

    #[test]
    fn escaped_xmp_fields_round_trip() {
        let fields = EditableMetadata {
            title: "Test & trial <1>".into(),
            description: "Second line\nTürkçe".into(),
            author: "Orhan, Ayşe".into(),
            copyright: "Text 'quoted'".into(),
            keywords: "photo, kitty".into(),
            taken: String::new(),
        };
        let packet = update(None, &EditableMetadata::default(), &fields).unwrap();
        assert_eq!(read(packet.as_bytes()).unwrap(), fields);
    }

    #[test]
    fn editing_one_field_preserves_translations_and_unrelated_elements() {
        let packet = format!(
            r#"<metadata><r:RDF xmlns:r="{RDF}"><r:Description xmlns:dc="{DC}" dc:identifier="retain" dc:rights="Keep me"><dc:title><r:Alt><r:li xml:lang="x-default">Old</r:li><r:li xml:lang="fr">Ancien</r:li></r:Alt></dc:title></r:Description></r:RDF></metadata>"#
        );
        let previous = read(packet.as_bytes()).unwrap();
        let updated = EditableMetadata {
            title: "New".into(),
            copyright: "New rights".into(),
            ..previous.clone()
        };
        let patched = update(Some(packet.as_bytes()), &previous, &updated).unwrap();
        assert_eq!(read(patched.as_bytes()).unwrap(), updated);
        assert!(patched.contains("dc:identifier=\"retain\""));
        assert!(patched.contains("Ancien"));
        assert!(!patched.contains("Keep me"));
    }
}
