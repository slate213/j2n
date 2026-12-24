use crate::classfile::{annotation_attrs_class, member_annotations, ClassFile, Member};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Entry {
    pub class_pat: String,
    pub method_pat: Option<String>,
    pub desc_pat: Option<String>,
}

impl Entry {
    fn parse(line: &str) -> Option<Entry> {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            return None;
        }
        let mut parts = line.splitn(2, '#');
        let class_pat = parts.next()?.trim().to_string();
        if class_pat.is_empty() {
            return None;
        }
        let rest = parts.next();
        match rest {
            None => Some(Entry {
                class_pat,
                method_pat: None,
                desc_pat: None,
            }),
            Some(rest) => {
                let rest = rest.trim();
                if rest.is_empty() {
                    return Some(Entry {
                        class_pat,
                        method_pat: None,
                        desc_pat: None,
                    });
                }
                if let Some((m, d)) = rest.split_once('!') {
                    Some(Entry {
                        class_pat,
                        method_pat: Some(m.trim().to_string()),
                        desc_pat: Some(d.trim().to_string()),
                    })
                } else if let Some((m, d)) = rest.split_once('#') {
                    Some(Entry {
                        class_pat,
                        method_pat: Some(m.trim().to_string()),
                        desc_pat: Some(d.trim().to_string()),
                    })
                } else {
                    Some(Entry {
                        class_pat,
                        method_pat: Some(rest.to_string()),
                        desc_pat: None,
                    })
                }
            }
        }
    }

    pub fn matches(&self, class: &str, method: &str, desc: &str) -> bool {
        if !wildcard_match(&self.class_pat, class) {
            return false;
        }
        match &self.method_pat {
            None => true,
            Some(mp) => {
                if !wildcard_match(mp, method) {
                    return false;
                }
                match &self.desc_pat {
                    None => true,
                    Some(dp) => wildcard_match(dp, desc),
                }
            }
        }
    }
}

pub fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    wildcard_rec(p, t)
}

fn wildcard_rec(p: &[u8], t: &[u8]) -> bool {
    if p.is_empty() {
        return t.is_empty();
    }
    if p.len() >= 2 && p[0] == b'*' && p[1] == b'*' {
        for i in 0..=t.len() {
            if wildcard_rec(&p[2..], &t[i..]) {
                return true;
            }
        }
        return false;
    }
    if p[0] == b'*' {
        let mut i = 0;
        loop {
            if wildcard_rec(&p[1..], &t[i..]) {
                return true;
            }
            if i < t.len() && t[i] != b'/' {
                i += 1;
            } else {
                return false;
            }
        }
    }
    !t.is_empty() && p[0] == t[0] && wildcard_rec(&p[1..], &t[1..])
}

#[derive(Clone, Debug, Default)]
pub struct MethodFilter {
    pub whitelist: Vec<Entry>,
    pub blacklist: Vec<Entry>,
    pub annotations: bool,
}

impl MethodFilter {
    pub fn from_files(
        whitelist: Option<&Path>,
        blacklist: Option<&Path>,
        annotations: bool,
    ) -> Result<Self, String> {
        let mut f = MethodFilter {
            whitelist: Vec::new(),
            blacklist: Vec::new(),
            annotations,
        };
        if let Some(p) = whitelist {
            let text = fs::read_to_string(p)
                .map_err(|e| format!("failed to read whitelist {}: {}", p.display(), e))?;
            f.whitelist = parse_entries(&text);
        }
        if let Some(p) = blacklist {
            let text = fs::read_to_string(p)
                .map_err(|e| format!("failed to read blacklist {}: {}", p.display(), e))?;
            f.blacklist = parse_entries(&text);
        }
        Ok(f)
    }

    pub fn is_blacklisted(&self, class: &str, method: &str, desc: &str) -> bool {
        self.blacklist.iter().any(|e| e.matches(class, method, desc))
    }

    pub fn is_whitelisted(&self, class: &str, method: &str, desc: &str) -> bool {
        self.whitelist.iter().any(|e| e.matches(class, method, desc))
    }

    pub fn should_convert(&self, class: &ClassFile, method: &Member) -> bool {
        let class_name = match std::str::from_utf8(class.class_name().unwrap_or(b"")) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let method_name = match std::str::from_utf8(class.member_name(method).unwrap_or(b"")) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let desc = match std::str::from_utf8(class.member_desc(method).unwrap_or(b"")) {
            Ok(s) => s,
            Err(_) => return false,
        };
        if self.is_blacklisted(class_name, method_name, desc) {
            return false;
        }
        if !self.whitelist.is_empty() && !self.is_whitelisted(class_name, method_name, desc) {
            return false;
        }
        if self.annotations {
            let method_anns = member_annotations(class, method);
            if method_anns.iter().any(|d| d.ends_with("/Native;")) {
                return true;
            }
            let class_anns = annotation_attrs_class(class, &class.attributes);
            if class_anns.iter().any(|d| d.ends_with("/Native;"))
                && !method_anns.iter().any(|d| d.ends_with("/NotNative;"))
            {
                return true;
            }
            return false;
        }
        true
    }
}

fn parse_entries(text: &str) -> Vec<Entry> {
    text.lines().filter_map(Entry::parse).collect()
}
