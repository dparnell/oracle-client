//! Values of the type JSON as text, in the forms of `SET JSONPRINT`.
use oraclient::Json;

/// Form in which JSON is printed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum JsonPrint {
    #[default]
    Normal,
    /// Each member and element on a line of its own.
    Pretty,
    /// Characters beyond ASCII are escaped.
    Ascii,
}

impl std::fmt::Display for JsonPrint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            JsonPrint::Normal => "NORMAL",
            JsonPrint::Pretty => "PRETTY",
            JsonPrint::Ascii => "ASCII",
        })
    }
}

impl JsonPrint {
    pub fn text(self, value: &Json) -> String {
        match self {
            JsonPrint::Normal => value.to_string(),
            JsonPrint::Pretty => {
                let mut text = String::new();
                write_pretty(&mut text, value, 0);
                text
            }
            JsonPrint::Ascii => value.to_ascii(),
        }
    }
}

/// Appends a value in the layout of the server's `JSON_SERIALIZE(... PRETTY)`.
fn write_pretty(text: &mut String, value: &Json, depth: usize) {
    let indent = |text: &mut String, depth: usize| *text += &"  ".repeat(depth);
    let is_nested = |v: &Json| matches!(v, Json::Object(_) | Json::Array(_));
    let (open, close, items): (_, _, Vec<(Option<&String>, &Json)>) = match value {
        Json::Object(members) => ('{', '}', members.iter().map(|(name, v)| (Some(name), v)).collect()),
        Json::Array(elements) => ('[', ']', elements.iter().map(|v| (None, v)).collect()),
        scalar => {
            *text += &scalar.to_string();
            return;
        }
    };
    text.push(open);
    text.push('\n');
    for (i, (name, v)) in items.iter().enumerate() {
        indent(text, depth + 1);
        if let Some(name) = name {
            *text += &format!("{} :", Json::String((*name).clone()));
            // What is nested begins below its name.
            if is_nested(v) {
                text.push('\n');
                indent(text, depth + 1);
            } else {
                text.push(' ');
            }
        }
        write_pretty(text, v, depth + 1);
        *text += if i + 1 < items.len() { ",\n" } else { "\n" };
    }
    indent(text, depth);
    text.push(close);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_like_the_server() {
        let value: Json =
            r#"{"a":1,"b":[1,2.5,{"c":"e","d":[]},[]],"e":{},"f":null,"h":{"i":{"j":"x\ny"}},"k":[[1,2]]}"#.parse().unwrap();
        // The output of JSON_SERIALIZE on a server of release 19.
        let expected = r#"{
  "a" : 1,
  "b" :
  [
    1,
    2.5,
    {
      "c" : "e",
      "d" :
      [
      ]
    },
    [
    ]
  ],
  "e" :
  {
  },
  "f" : null,
  "h" :
  {
    "i" :
    {
      "j" : "x\ny"
    }
  },
  "k" :
  [
    [
      1,
      2
    ]
  ]
}"#;
        assert_eq!(JsonPrint::Pretty.text(&value), expected);
        assert_eq!(JsonPrint::Pretty.text(&Json::Null), "null");
        assert_eq!(JsonPrint::Ascii.text(&Json::from("\u{e9}")), r#""\u00E9""#);
    }
}
