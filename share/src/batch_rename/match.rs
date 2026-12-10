use regex::Regex;

/// 模拟 JS 的 `String.prototype.substring(start, end)`：
/// - 负数按 0 处理
/// - 超过长度按长度处理
/// - start > end 时互换
/// - 使用 UTF-16 索引（与 JS 一致）
fn js_substring(s: &str, start: i64, end: i64) -> String {
    let utf16: Vec<u16> = s.encode_utf16().collect();
    let len = utf16.len() as i64;
    let mut a = start.clamp(0, len) as usize;
    let mut b = end.clamp(0, len) as usize;
    if a > b {
        std::mem::swap(&mut a, &mut b);
    }
    String::from_utf16_lossy(&utf16[a..b])
}

/// 模拟 JS 的 `String.prototype.indexOf(str)`（首次出现），返回 UTF-16 索引，找不到为 -1
fn js_index_of(s: &str, search: &str) -> i64 {
    match s.find(search) {
        Some(byte_idx) => s[..byte_idx].encode_utf16().count() as i64,
        None => -1,
    }
}

/// 模拟 JS 的 `String.prototype.search(regex)`，返回首次匹配的 UTF-16 索引，找不到为 -1
fn js_regex_search(s: &str, pat: &str) -> i64 {
    let re = Regex::new(pat).expect("invalid regex");
    match re.find(s) {
        Some(m) => s[..m.start()].encode_utf16().count() as i64,
        None => -1,
    }
}

/// 对应 `formCName.trim().replace(/<[^>]+>/g, '')`
fn strip_html_tags(s: &str) -> String {
    let re = Regex::new(r"<[^>]+>").unwrap();
    re.replace_all(s.trim(), "").into_owned()
}

pub fn get_name(package_type: &str, form_c_name: &str, model: Option<String>) -> String {
    let form_c_name = strip_html_tags(form_c_name);
    let model = model.unwrap_or("".to_string());
    let model = model.trim();

    if model.is_empty() || model == "null" {
        if form_c_name.contains("外配") {
            let index_keyword = js_index_of(&form_c_name, "外配");
            return format!(
                "{}",
                js_substring(&form_c_name, 0, index_keyword - 1)
            );
        } else if form_c_name.contains("内置") {
            let index_keyword = js_index_of(&form_c_name, "内置");
            return format!(
                "{}",
                js_substring(&form_c_name, 0, index_keyword - 1)
            );
        } else {
            return form_c_name;
        }
    }

    match package_type {
        // case '0'
        "0" => model.to_string(),

        // case '1'
        "1" => {
            let pack_c_position = js_regex_search(&form_c_name, r"与(.+)包装在一起");
            let watt_hour_position =
                js_regex_search(&form_c_name, r"\s?\d+\.?\d+\s?[mMkK]?[Ww][Hh]");
            // 设备名称在前面：与xxx电池包装在一起
            if pack_c_position < watt_hour_position {
                // indexModel[0] 不存在时 JS 为 undefined → substring(0, undefined) === ""
                format!(
                    "{} ({}) ",
                    js_substring(&form_c_name, 0, pack_c_position - 1),
                    model
                )
            } else {
                // 电池名称在前面
                let sub = js_substring(&form_c_name, pack_c_position + 1, i64::MAX);
                let replaced = sub
                    .replace("包装在一起)", "")
                    .replace("包装在一起 )", "")
                    .replace("包装在一起）", "")
                    .replace("包装在一起 ）", "");
                format!("{} 外配({}) ", replaced, model)
            }
        }

        // case '2'
        "2" => {
            let index_keyword = js_index_of(&form_c_name, "内置");
            format!(
                "{} 内置({})",
                js_substring(&form_c_name, 0, index_keyword - 1),
                model
            )
        }

        _ => String::new(),
    }
}
