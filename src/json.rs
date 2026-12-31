//! Reads and writes the small files that the program keeps for itself.

use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Whole(i64),
    Real(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, name: &str) -> &Json {
        match self {
            Json::Object(all) => all.iter().find(|(one, _)| one == name).map_or(&Json::Null, |(_, value)| value),
            _ => &Json::Null,
        }
    }

    pub fn whole(&self) -> i64 {
        match self {
            Json::Whole(n) => *n,
            Json::Real(n) => *n as i64,
            _ => 0,
        }
    }

    pub fn is_true(&self) -> bool {
        *self == Json::Bool(true)
    }

    pub fn text(&self) -> &str {
        match self {
            Json::Text(text) => text,
            _ => "",
        }
    }

    pub fn list(&self) -> &[Json] {
        match self {
            Json::List(list) => list,
            _ => &[],
        }
    }

    pub fn texts(&self) -> Vec<String> {
        self.list().iter().map(|one| one.text().to_string()).collect()
    }

    pub fn numbers<const N: usize>(&self) -> [i32; N] {
        let mut all = [0; N];
        all.iter_mut().zip(self.list()).for_each(|(to, one)| *to = one.whole() as i32);
        all
    }

    pub fn of_texts(list: &[String]) -> Json {
        Json::List(list.iter().cloned().map(Json::Text).collect())
    }

    pub fn of_numbers(list: &[i32]) -> Json {
        Json::List(list.iter().map(|n| Json::Whole(*n as i64)).collect())
    }

    /// Makes an object from names and values.
    pub fn object<const N: usize>(all: [(&str, Json); N]) -> Json {
        Json::Object(all.into_iter().map(|(name, value)| (name.to_string(), value)).collect())
    }

    pub fn write(&self) -> String {
        let mut to = String::new();
        self.write_to(&mut to);
        to
    }

    fn write_to(&self, to: &mut String) {
        match self {
            Json::Null => to.push_str("null"),
            Json::Bool(on) => to.push_str(if *on { "true" } else { "false" }),
            Json::Whole(n) => _ = write!(to, "{n}"),
            Json::Real(n) => _ = write!(to, "{n}"),
            Json::Text(text) => quote(text, to),
            Json::List(list) => {
                to.push('[');
                for (i, one) in list.iter().enumerate() {
                    if i > 0 {
                        to.push(',');
                    }
                    one.write_to(to);
                }
                to.push(']');
            }
            Json::Object(all) => {
                to.push('{');
                for (i, (name, value)) in all.iter().enumerate() {
                    if i > 0 {
                        to.push(',');
                    }
                    quote(name, to);
                    to.push(':');
                    value.write_to(to);
                }
                to.push('}');
            }
        }
    }

    pub fn read(text: &str) -> Option<Json> {
        let mut r = Reader { text: text.as_bytes(), at: 0 };
        let value = r.value(0)?;
        r.skip();
        (r.at == r.text.len()).then_some(value)
    }
}

fn quote(text: &str, to: &mut String) {
    to.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                to.push('\\');
                to.push(c);
            }
            c if (c as u32) < 32 => _ = write!(to, "\\u{:04x}", c as u32),
            c => to.push(c),
        }
    }
    to.push('"');
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn skip(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn next(&mut self, what: &str) -> Option<()> {
        self.skip();
        self.text[self.at..].starts_with(what.as_bytes()).then(|| self.at += what.len())
    }

    fn value(&mut self, deep: usize) -> Option<Json> {
        self.skip();
        if deep > 20 {
            return None;
        }
        match *self.text.get(self.at)? {
            b'n' => self.next("null").map(|_| Json::Null),
            b't' => self.next("true").map(|_| Json::Bool(true)),
            b'f' => self.next("false").map(|_| Json::Bool(false)),
            b'"' => self.string().map(Json::Text),
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                while self.next("]").is_none() {
                    if !list.is_empty() {
                        self.next(",")?;
                    }
                    list.push(self.value(deep + 1)?);
                }
                Some(Json::List(list))
            }
            b'{' => {
                self.at += 1;
                let mut all = Vec::new();
                while self.next("}").is_none() {
                    if !all.is_empty() {
                        self.next(",")?;
                    }
                    self.skip();
                    let name = self.string()?;
                    self.next(":")?;
                    all.push((name, self.value(deep + 1)?));
                }
                Some(Json::Object(all))
            }
            _ => {
                let from = self.at;
                while self.text.get(self.at).is_some_and(|c| c.is_ascii_digit() || b"+-.eE".contains(c)) {
                    self.at += 1;
                }
                let text = std::str::from_utf8(&self.text[from..self.at]).ok()?;
                text.parse().map(Json::Whole).or_else(|_| text.parse().map(Json::Real)).ok()
            }
        }
    }

    fn string(&mut self) -> Option<String> {
        self.next("\"")?;
        let mut raw = Vec::new();
        loop {
            let c = *self.text.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(raw).ok(),
                b'\\' => {
                    let what = *self.text.get(self.at)?;
                    self.at += 1;
                    let c = match what {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => self.unit()?,
                        c => c as char,
                    };
                    raw.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                c => raw.push(c),
            }
        }
    }

    /// Four digits, or two times four for what doesn't fit in there.
    fn unit(&mut self) -> Option<char> {
        let four = |r: &mut Self| {
            let digits = std::str::from_utf8(r.text.get(r.at..r.at + 4)?).ok()?;
            r.at += 4;
            u32::from_str_radix(digits, 16).ok()
        };
        let one = four(self)?;
        if (0xD800..0xDC00).contains(&one) {
            self.next("\\u")?;
            let two = four(self)?;
            return char::from_u32(0x10000 + ((one - 0xD800) << 10) + two.wrapping_sub(0xDC00));
        }
        char::from_u32(one)
    }
}

/// Writes a new file first, so that a crash can't leave half of one.
pub fn save(path: &std::path::Path, text: &str) -> bool {
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    std::fs::write(&new, text).and_then(|_| std::fs::rename(&new, path)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        let text = r#"{"Process":12,"Hidden":true,"Windows":[{"Window":65552,"At":[-1,2,3,4]}],"Name":"a \"b\" \\ é \u0001","Null":null,"Part":0.5,"None":[],"Empty":{}}"#;
        let all = Json::read(text).unwrap();
        assert_eq!(all.write(), text);
        assert_eq!(all.get("Windows").list()[0].get("At").numbers(), [-1, 2, 3, 4]);
        assert_eq!(Json::read(" [ 1 , \"\\ud83d\\ude00\\n\" ] ").unwrap().list()[1].text(), "😀\n");
        for wrong in ["", "{", "[1", "[1,]", "{\"a\"}", "nul", "\"abc", "[1] 2", "\"\\u12\"", "-", &"[".repeat(99)] {
            assert_eq!(Json::read(wrong), None, "{wrong}");
        }
    }
}
