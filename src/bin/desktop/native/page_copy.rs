use super::*;

// A generic web Copy control is never sufficient evidence of a selection.
fn eligible(annotation: bool, compact: bool, distance_squared: i64) -> bool {
    annotation && compact && distance_squared <= 360 * 360
}

#[test]
fn reject_unrelated_or_distant_controls() {
    assert!(!eligible(false, true, 1));
    assert!(!eligible(true, false, 1));
    assert!(!eligible(true, true, 361 * 361));
    assert!(eligible(true, true, 80 * 80));
}

struct CopyButtonCandidate {
    elem: IUIAutomationElement,
    cx: i32,
    cy: i32,
    score: i32,
}

const EXACT_COPY_LABELS: &[&str] = &[
    "复制",
    "复制文本",
    "复制内容",
    "复制选中",
    "复制选区",
    "Copy",
    "Copy text",
    "Copy selection",
];

pub(super) fn is_copy_action_label(raw: &str) -> bool {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric() && !('\u{4e00}'..='\u{9fff}').contains(&c));
    if trimmed.is_empty() {
        return false;
    }
    if EXACT_COPY_LABELS
        .iter()
        .any(|&label| trimmed.eq_ignore_ascii_case(label))
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let excluded = [
        "复制代码",
        "复制链接",
        "复制网址",
        "复制地址",
        "复制标题",
        "复制书名",
        "复制图片",
        "复制表格",
        "复制口令",
        "复制id",
        "copy code",
        "copy link",
        "copy url",
        "copy address",
        "copy image",
        "copy id",
    ];
    if excluded.iter().any(|bad| lower.contains(bad)) {
        return false;
    }
    if let Some(rest) = trimmed.strip_prefix("复制") {
        let rest = rest.trim();
        return rest.is_empty() || rest.starts_with('(') || rest.starts_with('（');
    }
    if let Some(rest) = lower.strip_prefix("copy") {
        let rest = rest.trim();
        return rest.is_empty() || rest.starts_with('(');
    }
    false
}

pub(super) fn is_selection_toolbar_sibling_label(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || is_copy_action_label(s) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    const CN_KEYWORDS: &[&str] = &[
        "马克笔",
        "波浪线",
        "写想法",
        "看想法",
        "删除划线",
        "删除马克笔",
        "删除波浪线",
        "删除直线",
        "问书",
        "高亮",
        "划线",
        "下划线",
        "荧光笔",
        "删除线",
        "批注",
        "记笔记",
        "写笔记",
        "摘录",
        "词典",
        "纠错",
        "搜一搜",
    ];
    const EN_KEYWORDS: &[&str] = &[
        "highlight",
        "underline",
        "strikethrough",
        "annotate",
        "look up",
    ];
    CN_KEYWORDS.iter().any(|&kw| s.contains(kw)) || EN_KEYWORDS.iter().any(|&kw| lower.contains(kw))
}

fn or_conditions(
    uia: &IUIAutomation,
    mut iter: impl Iterator<Item = IUIAutomationCondition>,
) -> windows::core::Result<IUIAutomationCondition> {
    let first = iter
        .next()
        .ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))?;
    let mut acc = first;
    for next in iter {
        acc = unsafe { uia.CreateOrCondition(&acc, &next)? };
    }
    Ok(acc)
}

unsafe fn find_web_document(
    uia: &IUIAutomation,
    target_hwnd: isize,
    target_pid: u32,
    cursor: Option<(i32, i32)>,
) -> Option<IUIAutomationElement> {
    let walker = uia.ControlViewWalker().ok()?;
    let pick_outer_doc = |start: IUIAutomationElement| -> Option<IUIAutomationElement> {
        if start.CurrentProcessId().ok()? as u32 != target_pid {
            return None;
        }
        let mut cur = start;
        let mut top_doc = None;
        for _ in 0..32 {
            if cur.CurrentControlType() == Ok(UIA_DocumentControlTypeId) {
                if let Ok(r) = cur.CurrentBoundingRectangle() {
                    if r.right > r.left && r.bottom > r.top {
                        top_doc = Some(cur.clone());
                    }
                }
            }
            let Ok(parent) = walker.GetParentElement(&cur) else {
                break;
            };
            if parent
                .CurrentNativeWindowHandle()
                .map(|h| h.0 as isize)
                .ok()
                == Some(target_hwnd)
            {
                break;
            }
            cur = parent;
        }
        top_doc
    };

    if let Ok(focused) = uia.GetFocusedElement() {
        if let Some(doc) = pick_outer_doc(focused) {
            return Some(doc);
        }
    }
    if let Some((x, y)) = cursor {
        let hwnd_at = WindowFromPoint(POINT { x, y });
        if !hwnd_at.is_null() && GetAncestor(hwnd_at, GA_ROOT) as isize == target_hwnd {
            if let Ok(at_pt) = uia.ElementFromPoint(WinPoint { x, y }) {
                if let Some(doc) = pick_outer_doc(at_pt) {
                    return Some(doc);
                }
            }
        }
    }
    let root = uia.ElementFromHandle(WinHwnd(target_hwnd as _)).ok()?;
    let doc_cond = uia
        .CreatePropertyCondition(
            UIA_ControlTypePropertyId,
            &VARIANT::from(UIA_DocumentControlTypeId.0),
        )
        .ok()?;
    let docs = root.FindAll(TreeScope_Descendants, &doc_cond).ok()?;
    let count = docs.Length().ok()?;
    let mut best: Option<(i64, IUIAutomationElement)> = None;
    for i in 0..count {
        let Ok(el) = docs.GetElement(i) else {
            continue;
        };
        if el
            .CurrentIsOffscreen()
            .map(|b| b.as_bool())
            .unwrap_or(false)
        {
            continue;
        }
        let Ok(r) = el.CurrentBoundingRectangle() else {
            continue;
        };
        let (w, h) = ((r.right - r.left) as i64, (r.bottom - r.top) as i64);
        if w > 50 && h > 50 {
            let area = w * h;
            if best.as_ref().is_none_or(|(best_area, _)| area > *best_area) {
                best = Some((area, el));
            }
        }
    }
    best.map(|(_, el)| el)
}

unsafe fn inspect_toolbar_context(
    uia: &IUIAutomation,
    walker: &IUIAutomationTreeWalker,
    elem: &IUIAutomationElement,
    elem_rect: WinRect,
) -> (bool, bool) {
    let ew = elem_rect.right - elem_rect.left;
    let eh = elem_rect.bottom - elem_rect.top;
    let mut cur = elem.clone();
    let mut container: Option<(IUIAutomationElement, WinRect)> = None;
    for _ in 0..5 {
        let Ok(parent) = walker.GetParentElement(&cur) else {
            break;
        };
        if parent.CurrentControlType() == Ok(UIA_DocumentControlTypeId) {
            break;
        }
        let Ok(pr) = parent.CurrentBoundingRectangle() else {
            break;
        };
        let (pw, ph) = (pr.right - pr.left, pr.bottom - pr.top);
        if pw > 1200 || ph > 300 {
            break;
        }
        if pw >= ew && ph >= eh && (pw > ew + 16 || ph > eh + 16) {
            container = Some((parent.clone(), pr));
        }
        cur = parent;
    }
    let Some((toolbar, tr)) = container else {
        return (false, false);
    };
    let is_compact_popup = (tr.right - tr.left) <= 960 && (tr.bottom - tr.top) <= 180;
    let Ok(true_cond) = uia.CreateTrueCondition() else {
        return (false, is_compact_popup);
    };
    let Ok(nodes) = toolbar.FindAll(TreeScope_Descendants, &true_cond) else {
        return (false, is_compact_popup);
    };
    let count = nodes.Length().unwrap_or(0).min(80);
    for i in 0..count {
        let Ok(node) = nodes.GetElement(i) else {
            continue;
        };
        if let Ok(name) = node.CurrentName() {
            let s = name.to_string();
            if is_selection_toolbar_sibling_label(&s) {
                return (true, is_compact_popup);
            }
        }
    }
    (false, is_compact_popup)
}

pub(super) fn invoke(target: Target) -> Option<u32> {
    let target_hwnd = target.hwnd;
    let target_pid = target.pid;
    let (ax, ay) = target.cursor?;
    with_uia(|uia| unsafe {
        let cursor = Some((ax, ay));
        let mut win_rect = RECT::default();
        if GetWindowRect(target_hwnd as _, &mut win_rect) == 0 {
            return Ok(None);
        }
        let walker = uia.RawViewWalker()?;
        for attempt in 0..=1 {
            if attempt > 0 {
                sleep(Duration::from_millis(120));
            }
            let Some(doc) = find_web_document(uia, target_hwnd, target_pid, cursor) else {
                continue;
            };
            let doc_ready = walker.GetFirstChildElement(&doc).is_ok();
            if !doc_ready && attempt == 0 {
                continue;
            }
            let doc_rect = doc.CurrentBoundingRectangle().ok();
            let name_conds = EXACT_COPY_LABELS.iter().filter_map(|&label| {
                uia.CreatePropertyConditionEx(
                    UIA_NamePropertyId,
                    &VARIANT::from(BSTR::from(label)),
                    PropertyConditionFlags_IgnoreCase,
                )
                .ok()
            });
            let mut candidates_raw: Vec<IUIAutomationElement> = Vec::new();
            if let Ok(cond) = or_conditions(uia, name_conds) {
                if let Ok(arr) = doc.FindAll(TreeScope_Descendants, &cond) {
                    let n = arr.Length().unwrap_or(0).min(40);
                    for i in 0..n {
                        if let Ok(el) = arr.GetElement(i) {
                            candidates_raw.push(el);
                        }
                    }
                }
            }
            // Secondary scan on button/menuitem controls in case label has extra suffix like "复制(C)"
            if candidates_raw.is_empty() {
                let btn_conds = [UIA_ButtonControlTypeId.0, UIA_MenuItemControlTypeId.0]
                    .into_iter()
                    .filter_map(|id| {
                        uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(id))
                            .ok()
                    });
                if let Ok(cond) = or_conditions(uia, btn_conds) {
                    if let Ok(arr) = doc.FindAll(TreeScope_Descendants, &cond) {
                        let n = arr.Length().unwrap_or(0).min(120);
                        for i in 0..n {
                            if let Ok(el) = arr.GetElement(i) {
                                if let Ok(name) = el.CurrentName() {
                                    if is_copy_action_label(&name.to_string()) {
                                        candidates_raw.push(el);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let mut best: Option<CopyButtonCandidate> = None;
            for el in candidates_raw {
                if !el.CurrentIsEnabled().map(|b| b.as_bool()).unwrap_or(true) {
                    continue;
                }
                if el
                    .CurrentIsOffscreen()
                    .map(|b| b.as_bool())
                    .unwrap_or(false)
                {
                    continue;
                }
                let Ok(r) = el.CurrentBoundingRectangle() else {
                    continue;
                };
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                if !(8..=260).contains(&w) || !(8..=140).contains(&h) {
                    continue;
                }
                let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                if cx <= win_rect.left
                    || cx >= win_rect.right
                    || cy <= win_rect.top
                    || cy >= win_rect.bottom
                {
                    continue;
                }
                if let Some(dr) = doc_rect {
                    if dr.right > dr.left
                        && dr.bottom > dr.top
                        && (cx < dr.left || cx > dr.right || cy < dr.top || cy > dr.bottom)
                    {
                        continue;
                    }
                }

                let (has_annotation_sibling, is_compact_popup) =
                    inspect_toolbar_context(uia, &walker, &el, r);

                let dist_sq =
                    (i64::from(cx) - i64::from(ax)).pow(2) + (i64::from(cy) - i64::from(ay)).pow(2);
                if !eligible(has_annotation_sibling, is_compact_popup, dist_sq) {
                    continue;
                }

                let ct = el.CurrentControlType().unwrap_or_default();
                let is_interactive_ct = ct == UIA_ButtonControlTypeId
                    || ct == UIA_MenuItemControlTypeId
                    || ct == UIA_HyperlinkControlTypeId;
                let dist_penalty = ((dist_sq as f64).sqrt().round() as i32).min(5000);
                let score = (if is_interactive_ct { 50 } else { 0 }) - dist_penalty;

                if best.as_ref().is_none_or(|b| score > b.score) {
                    best = Some(CopyButtonCandidate {
                        elem: el,
                        cx,
                        cy,
                        score,
                    });
                }
            }
            if let Some(candidate) = best {
                let point = WinPoint {
                    x: candidate.cx,
                    y: candidate.cy,
                };
                let hit = uia.ElementFromPoint(point)?;
                let el = candidate.elem;
                if !uia.CompareElements(&el, &hit)?.as_bool()
                    || !is_copy_action_label(&el.CurrentName()?.to_string())
                    || !el.CurrentIsEnabled()?.as_bool()
                    || el.CurrentIsOffscreen()?.as_bool()
                {
                    return Ok(None);
                }
                let pattern =
                    el.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)?;
                if !target.same_window(Target::current())
                    || cursor_pos() != cursor
                    || GetAsyncKeyState(VK_LBUTTON.into()) < 0
                    || GetAsyncKeyState(VK_RBUTTON.into()) < 0
                {
                    return Ok(None);
                }
                let seq = GetClipboardSequenceNumber();
                pattern.Invoke()?;
                return Ok(Some(seq));
            }
        }
        Ok(None)
    })
    .flatten()
}
