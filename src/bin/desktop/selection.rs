use kuchikiki::{traits::TendrilSink, NodeRef};

pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace(['\r', '\u{2028}'], "\n")
        .replace('\u{2029}', "\n\n")
}

fn block(out: &mut String, lines: usize) {
    if !out.is_empty() {
        let missing = lines.saturating_sub(out.chars().rev().take_while(|&c| c == '\n').count());
        out.push_str(&"\n".repeat(missing));
    }
}

fn render(node: &NodeRef, depth: usize, list: Option<usize>) -> Option<String> {
    if depth > 80 {
        return None;
    }
    if let Some(text) = node.as_text() {
        let s = text.borrow();
        if s.contains('\n') && s.trim().is_empty() {
            return Some(String::new());
        }
        return Some(s.replace('\u{a0}', " "));
    }
    let tag = node
        .as_element()
        .map(|e| e.name.local.as_ref())
        .unwrap_or("");
    let attr = |key: &str| {
        node.as_element()?
            .attributes
            .borrow()
            .get(key)
            .map(str::to_owned)
    };
    let style = attr("style")
        .unwrap_or_default()
        .to_lowercase()
        .replace(' ', "");
    if style.contains("display:none") || style.contains("visibility:hidden") {
        return Some(String::new());
    }
    if tag == "br" {
        return Some("\n".into());
    }
    if tag == "pre" {
        let code = node.text_contents();
        let fence = if code.contains("```") { "~~~~" } else { "```" };
        return Some(format!("{fence}\n{}\n{fence}", code.trim_end_matches('\n')));
    }
    let mut out = String::new();
    let mut number = attr("start")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(1);
    let mut pending = 0;
    for child in node.children() {
        let name = child
            .as_element()
            .map(|e| e.name.local.as_ref())
            .unwrap_or("");
        let index = if tag == "ol" && name == "li" {
            let n = number;
            number = number.saturating_add(1);
            Some(n)
        } else {
            None
        };
        let text = render(&child, depth + 1, index)?;
        if text.is_empty() {
            continue;
        }
        let space = match name {
            "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "blockquote" | "article"
            | "section" => 2,
            "div" | "li" | "ul" | "ol" | "tr" => 1,
            _ => 0,
        };
        block(&mut out, pending.max(space));
        if matches!(name, "th" | "td") && !out.is_empty() {
            out.push_str(" | ")
        }
        out.push_str(&text);
        pending = space;
    }
    if out.trim().is_empty() {
        return Some(out);
    }
    match tag {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            return Some(format!(
                "{} {}",
                "#".repeat((tag.as_bytes()[1] - b'0') as usize),
                out.trim()
            ))
        }
        "li" => {
            let prefix = list
                .map(|n| format!("{n}. "))
                .unwrap_or_else(|| "- ".into());
            let indent = " ".repeat(prefix.len());
            return Some(prefix + &out.trim().replace('\n', &format!("\n{indent}")));
        }
        "blockquote" => return Some(format!("> {}", out.replace('\n', "\n> "))),
        "code" if !out.contains('`') => return Some(format!("`{out}`")),
        "a" => {
            if let Some(url) =
                attr("href").filter(|u| u.starts_with("https://") || u.starts_with("http://"))
            {
                if !url.contains(['\n', '\r', '<', '>']) {
                    return Some(format!("[{}](<{url}>)", out.replace(']', "\\]")));
                }
            }
        }
        _ => {}
    }
    let marker = if matches!(tag, "strong" | "b")
        || ["bold", "700", "800", "900"]
            .iter()
            .any(|w| style.contains(&format!("font-weight:{w}")))
    {
        "**"
    } else if matches!(tag, "em" | "i") || style.contains("font-style:italic") {
        "*"
    } else if matches!(tag, "s" | "strike" | "del") {
        "~~"
    } else {
        ""
    };
    if !marker.is_empty() && !out.starts_with(marker) {
        out = out.replacen(out.trim(), &format!("{marker}{}{marker}", out.trim()), 1);
    }
    Some(out)
}

pub fn markdown(html: &str, plain: &str) -> Option<String> {
    if html.len() > 4 * 1024 * 1024 {
        return None;
    }
    let doc = kuchikiki::parse_html().one(normalize(html)).document_node;
    for node in doc
        .select("head,script,style,iframe,object,embed,template,svg,noscript,[hidden]")
        .ok()?
        .collect::<Vec<_>>()
    {
        node.as_node().detach()
    }
    let body = doc.select_first("body").ok()?;
    let result = render(body.as_node(), 0, None)?;
    let result = result.trim_matches('\n');
    // Some applications publish an incomplete HTML fragment or a flat span
    // alongside correctly indented or multi-paragraph Unicode text.
    if result.trim().is_empty()
        || result == plain
        || result.lines().count() < plain.trim_matches('\n').lines().count()
    {
        return None;
    }
    let letters = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let visible = letters(&body.text_contents());
    if !plain.is_empty() && letters(plain) != visible {
        let stripped = plain
            .lines()
            .map(|line| {
                let s = line.trim_start();
                let suffix = s.trim_start_matches(|c: char| c.is_ascii_digit());
                if suffix.len() < s.len() {
                    suffix.strip_prefix(". ").unwrap_or(s)
                } else {
                    s
                }
            })
            .collect::<String>();
        if letters(&stripped) != visible {
            return None;
        }
    }
    Some(result.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_paragraphs_and_styles() {
        let html="<h2>日程</h2><p>周六<strong>下午</strong><br>书房</p><p><a href='https://example.org'>地图</a></p><script>bad()</script>";
        assert_eq!(
            markdown(html, "日程周六下午书房地图").unwrap(),
            "## 日程\n\n周六**下午**\n书房\n\n[地图](<https://example.org>)"
        );
        assert_eq!(
            markdown("<ol><li>甲</li><li>乙</li></ol>", "1. 甲\n2. 乙"),
            None
        );
        assert_eq!(
            markdown("<ul><li>甲</li><li>乙</li></ul>", "甲乙").unwrap(),
            "- 甲\n- 乙"
        );
    }
    #[test]
    fn keep_plain_text_if_html_loses_content() {
        assert_eq!(normalize("a\r\n\r\n  b\rc\u{2029}d"), "a\n\n  b\nc\n\nd");
        assert_eq!(markdown("<div>甲乙</div>", "甲\n\n乙"), None);
        assert_eq!(markdown("<b>甲</b>", "甲乙"), None);
        assert_eq!(
            markdown("<pre>  x\n  y</pre>", "  x\n  y").unwrap(),
            "```\n  x\n  y\n```"
        );
    }
}
