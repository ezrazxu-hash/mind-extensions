use serde_json::{json, Value};
use std::collections::BTreeMap;

struct Edit {
    start: usize,
    end: usize,
    side_start: usize,
    side_end: usize,
    text: String,
    right: bool,
}

// Index both sides in base coordinates. Bound memory for very large documents.
fn edits(base: &[&str], side: &[&str], right: bool) -> Option<Vec<Edit>> {
    let (n, m) = (base.len(), side.len());
    if (n + 1).saturating_mul(m + 1) > 1_000_000 {
        return None;
    }
    let mut lcs = vec![0usize; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[at(i, j)] = if base[i] == side[j] {
                1 + lcs[at(i + 1, j + 1)]
            } else {
                lcs[at(i + 1, j)].max(lcs[at(i, j + 1)])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = vec![];
    while i < n || j < m {
        if i < n && j < m && base[i] == side[j] {
            i += 1;
            j += 1;
            continue;
        }
        let (start, k) = (i, j);
        while (i < n || j < m) && !(i < n && j < m && base[i] == side[j]) {
            if j == m || (i < n && lcs[at(i + 1, j)] >= lcs[at(i, j + 1)]) {
                i += 1
            } else {
                j += 1
            }
        }
        out.push(Edit {
            start,
            end: i,
            side_start: k,
            side_end: j,
            text: side[k..j].concat(),
            right,
        });
    }
    Some(out)
}
fn pieces(b: &str, l: &str, r: &str) -> Option<Vec<Value>> {
    let base = b.split_inclusive('\n').collect::<Vec<_>>();
    let mut seen = std::collections::HashSet::new();
    if base
        .iter()
        .any(|line| !line.trim().is_empty() && !seen.insert(line))
    {
        return None;
    }
    let mut changes = edits(&base, &l.split_inclusive('\n').collect::<Vec<_>>(), false)?;
    changes.extend(edits(
        &base,
        &r.split_inclusive('\n').collect::<Vec<_>>(),
        true,
    )?);
    changes.sort_by_key(|e| (e.start, e.end));
    let mut out = vec![];
    let mut cursor = 0;
    let mut local_offset = 0;
    let mut i = 0;
    while i < changes.len() {
        let first = &changes[i];
        let start = first.start;
        let mut end = first.end;
        let mut j = i + 1;
        while j < changes.len() {
            let next = &changes[j];
            if next.start > end || (next.start == end && end > start && next.end > next.start) {
                break;
            }
            end = end.max(next.end);
            j += 1
        }
        if start > cursor {
            local_offset += base[cursor..start]
                .iter()
                .map(|s| s.encode_utf16().count())
                .sum::<usize>();
            out.push(json!({"text":base[cursor..start].concat()}))
        }
        let play = |right| {
            let mut s = String::new();
            let mut p = start;
            for e in changes[i..j].iter().filter(|e| e.right == right) {
                s += &base[p..e.start].concat();
                s += &e.text;
                p = e.end
            }
            s + &base[p..end].concat()
        };
        let (a, c, old) = (play(false), play(true), base[start..end].concat());
        out.push(if a == c || c == old {
            json!({"text":a})
        } else if a == old {
            json!({"text":c})
        } else {
            json!({"base":old,"local":a,"remote":c,"local_offset":local_offset})
        });
        local_offset += a.encode_utf16().count();
        cursor = end;
        i = j;
    }
    if cursor < base.len() {
        out.push(json!({"text":base[cursor..].concat()}))
    }
    Some(out)
}

// Return indices, not byte offsets: the editor indexes JavaScript strings in UTF-16.
// A split, a join, or a repeated line cannot safely identify one replacement.
pub(crate) fn map_history(current: &str, old: &str, paragraph: bool) -> Vec<Option<usize>> {
    use std::collections::HashMap;
    fn units(text: &str, paragraph: bool) -> Vec<&str> {
        if paragraph {
            text.split("\n\n")
                .map(|s| s.trim_matches('\n'))
                .filter(|s| !s.is_empty())
                .collect()
        } else {
            text.split('\n').filter(|s| !s.is_empty()).collect()
        }
    }
    fn positions<'a>(items: &[&'a str]) -> HashMap<&'a str, Option<usize>> {
        let mut result = HashMap::new();
        for (i, s) in items.iter().enumerate() {
            result
                .entry(*s)
                .and_modify(|x| *x = None)
                .or_insert(Some(i));
        }
        result
    }
    let a = units(current, paragraph);
    let b = units(old, paragraph);
    let (left, right) = (positions(&a), positions(&b));
    let mut mapping: Vec<_> = a
        .iter()
        .map(|s| left[s].and_then(|_| right.get(s).copied().flatten()))
        .collect();
    if a == b {
        return mapping;
    }
    if let Some(changes) = edits(&a, &b, false) {
        for e in changes {
            if e.end != e.start + 1 || e.side_end != e.side_start + 1 {
                continue;
            }
            let (i, j) = (e.start, e.side_start);
            if left[a[i]].is_none()
                || right[b[j]].is_none()
                || left.contains_key(b[j])
                || right.contains_key(a[i])
            {
                continue;
            }
            let before = (i == 0 && j == 0) || (i > 0 && j > 0 && mapping[i - 1] == Some(j - 1));
            let after =
                (i + 1 == a.len() && j + 1 == b.len()) || mapping.get(i + 1) == Some(&Some(j + 1));
            if before && after {
                mapping[i] = Some(j)
            }
        }
    }
    mapping
}

pub(crate) fn plan(base: &str, local: &str, remote: &str) -> Option<Value> {
    let mut b: Value = serde_json::from_str(base).ok()?;
    let mut l: Value = serde_json::from_str(local).ok()?;
    let mut r: Value = serde_json::from_str(remote).ok()?;
    let mut plan = json!({});
    for field in ["title", "content", "note"] {
        let get = |v: &mut Value| -> Option<String> {
            match v.as_object_mut()?.remove(field) {
                None | Some(Value::Null) => Some(String::new()),
                Some(Value::String(s)) => Some(s),
                _ => None,
            }
        };
        let (old, a, c) = (get(&mut b)?, get(&mut l)?, get(&mut r)?);
        if a == c {
            continue;
        }
        let fallback = || vec![json!({"base":old,"local":a,"remote":c})];
        let parts = if a == old {
            vec![json!({"text":c})]
        } else if c == old {
            vec![json!({"text":a})]
        } else if field == "title"
            || [&old, &a, &c]
                .iter()
                .any(|s| s.contains("```") || s.contains("~~~") || s.contains('|'))
        {
            fallback()
        } else {
            pieces(&old, &a, &c).unwrap_or_else(fallback)
        };
        plan[field] = json!(parts)
    }
    if l != r || plan.as_object()?.is_empty() {
        return None;
    }
    Some(plan)
}
pub(crate) fn resolve(
    plan: &Value,
    answers: &BTreeMap<String, String>,
    source: &str,
) -> Result<String, String> {
    let mut body: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let mut count = 0;
    for (field, pieces) in plan.as_object().ok_or("合并方案无效")? {
        let mut result = String::new();
        for (i, p) in pieces.as_array().ok_or("合并片段无效")?.iter().enumerate() {
            if let Some(t) = p["text"].as_str() {
                result += t
            } else {
                count += 1;
                result += answers
                    .get(&format!("{field}:{i}"))
                    .ok_or("请确认所有冲突段落")?;
            }
        }
        if field == "content" && result.trim().is_empty() {
            return Err("合并后正文为空，请重新确认".into());
        }
        body[field] = json!(result);
    }
    if answers.len() != count {
        return Err("合并片段已变化".into());
    }
    Ok(body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_maps_moves_but_refuses_ambiguous_replacements() {
        assert_eq!(
            map_history("a\nb\nc", "x\na\nB\nc", false),
            vec![Some(1), Some(2), Some(3)]
        );
        assert_eq!(map_history("a\na", "a", false), vec![None, None]);
        assert_eq!(map_history("a\nb\nc", "a\ny\nz\nc", false)[1], None);
        assert_eq!(
            map_history("A\nB\n\nC", "C\n\nA\nB", true),
            vec![Some(1), Some(0)]
        );
        let plan = pieces("a\nb\nc", "a\nb\n本机", "很长的云端修改\nb\n远端").unwrap();
        assert_eq!(plan.last().unwrap()["local_offset"], 4);
    }
    #[test]
    fn merges_and_preserves_lines() {
        let p = pieces("甲\n乙\n丙", "改\n乙\n丙", "甲\n乙\n新").unwrap();
        assert_eq!(
            p.iter()
                .map(|v| v["text"].as_str().unwrap())
                .collect::<String>(),
            "改\n乙\n新"
        );
        assert_eq!(
            pieces("a\n", "a\nb\n", "a\nc\n").unwrap()[1]["local"],
            "b\n"
        );
        assert_eq!(pieces("a\nb", "a\n", "a\nc").unwrap()[1]["remote"], "c");
    }
}
