//! `COLUMN` and `ATTRIBUTE`: how the values of a column or an object's attribute are shown.
use crate::app::SqlPlus;
use crate::format::Format;
use crate::lexer::{lookup, Keyword, Words};
use crate::message::{sp2, Outcome};
use crate::settings::{OFF, ON};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Justify {
    Left,
    Center,
    Right,
}

/// What happens to values that are too wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    Character,
    Word,
    Truncate,
}

/// Attributes given with `COLUMN`.
#[derive(Debug, Clone)]
pub struct ColumnSpec {
    pub name: String,
    pub on: bool,
    pub alias: Option<String>,
    pub heading: Option<String>,
    /// The model as it was written.
    pub format: Option<String>,
    pub null: Option<String>,
    pub justify: Option<Justify>,
    pub print: Option<bool>,
    pub new_value: Option<String>,
    pub old_value: Option<String>,
    pub fold_before: bool,
    pub fold_after: bool,
    pub new_line: bool,
    pub wrap: Option<Wrap>,
    pub entity_map: Option<bool>,
    /// `COLUMN` alone does not list it.
    hidden: bool,
}

impl ColumnSpec {
    fn new(name: &str) -> ColumnSpec {
        ColumnSpec {
            name: name.to_string(),
            on: true,
            alias: None,
            heading: None,
            format: None,
            null: None,
            justify: None,
            print: None,
            new_value: None,
            old_value: None,
            fold_before: false,
            fold_after: false,
            new_line: false,
            wrap: None,
            entity_map: None,
            hidden: false,
        }
    }

    fn answers_to(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name) || self.alias.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(name))
    }

    /// The parsed format model. It was checked when it was given.
    pub fn format_model(&self) -> Option<Format> {
        self.format.as_deref().and_then(Format::parse)
    }

    /// The definition as `COLUMN name` lists it.
    fn show(&self, kind: &str, separator: Option<char>) -> String {
        let mut lines = vec![format!("{kind:<8} {} {}", self.name, if self.on { "ON" } else { "OFF" })];
        let mut text = |label: &str, value: String| lines.push(format!("{label:<8} {value}"));
        if let Some(a) = &self.alias {
            text("ALIAS", a.clone());
        }
        if let Some(h) = &self.heading {
            let separated = separator.filter(|s| h.contains(*s)).map_or(String::new(), |s| format!(" headsep '{s}'"));
            text("HEADING", format!("'{h}'{separated}"));
        }
        if let Some(f) = self.format.as_ref().filter(|f| !f.is_empty()) {
            text("FORMAT", f.clone());
        }
        if let Some(v) = &self.old_value {
            text("OLD_VALUE", v.clone());
        }
        if let Some(v) = &self.new_value {
            text("NEW_VALUE", v.clone());
        }
        if let Some(n) = &self.null {
            text("NULL", format!("'{n}'"));
        }
        if let Some(on) = self.entity_map {
            text("ENTMAP", if on { "ON" } else { "OFF" }.into());
        }
        let flags: String = [
            self.justify.map(|j| match j {
                Justify::Left => "JUSTIFY left ",
                Justify::Center => "JUSTIFY center ",
                Justify::Right => "JUSTIFY right ",
            }),
            self.print.map(|p| if p { "PRINT " } else { "NOPRINT " }),
            (self.fold_before || self.new_line).then_some("FOLD_BEFORE 1 "),
            self.fold_after.then_some("FOLD_AFTER 1 "),
            self.wrap.map(|w| match w {
                Wrap::Character => "wrap ",
                Wrap::Word => "word_wrap ",
                Wrap::Truncate => "truncate ",
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !flags.is_empty() {
            lines.push(flags);
        }
        lines.join("\n")
    }
}

/// Definitions of columns or attributes, the newest first.
#[derive(Debug, Default)]
pub struct Columns {
    list: Vec<ColumnSpec>,
}

/// Columns of the reports SQL*Plus makes itself: name, heading, format and whether words are kept together.
const BUILT_IN: &[(&str, &str, &str, bool)] = &[
    ("NAME_COL_PLUS_SHOW_EDITION", "EDITION", "a30", true),
    ("result_plus_xquery", "Result Sequence", "", false),
    ("other_plus_exp", "", "a44", false),
    ("other_tag_plus_exp", "", "a29", false),
    ("object_node_plus_exp", "", "a8", false),
    ("plan_plus_exp", "", "a60", false),
    ("parent_id_plus_exp", "p", "990", false),
    ("id_plus_exp", "i", "990", false),
    ("droptime_plus_show_recyc", "DROP TIME", "a19", false),
    ("objtype_plus_show_recyc", "OBJECT TYPE", "a12", false),
    ("objectname_plus_show_recyc", "RECYCLEBIN NAME", "a30", false),
    ("origname_plus_show_recyc", "ORIGINAL NAME", "a16", false),
    ("SID_COL_PLUS_SHOW_SPPARAM", "SID", "a8", true),
    ("VALUE_COL_PLUS_SHOW_SPPARAM", "VALUE", "a28", true),
    ("NAME_COL_PLUS_SHOW_SPPARAM", "NAME", "a29", true),
    ("value_col_plus_show_param", "VALUE", "a30", false),
    ("name_col_plus_show_param", "NAME", "a36", false),
    ("units_col_plus_show_sga", "", "a15", false),
    ("name_col_plus_show_sga", "", "a24", false),
    ("ERROR", "", "A65", true),
    ("LINE/COL", "", "A8", false),
    ("ROWLABEL", "", "A15", false),
];

/// Those of reports that release 11.2 does not have. They are not listed.
const NEWER: &[(&str, &str, &str, bool)] = &[
    ("NAME_COL_PLUS_PDB_CONTAINER", "CON_NAME", "a30", true),
    ("NAME_COL_PLUS_PDB_CONTAINERID", "CON_ID", "a30", true),
    ("NAME_COL_PLUS_PDB_CON_ID", "CON_ID", "", false),
    ("NAME_COL_PLUS_PDB_NAME", "CON_NAME", "a30", true),
    ("NAME_COL_PLUS_PDB_OPEN_MODE", "OPEN MODE", "a10", false),
    ("NAME_COL_PLUS_PDB_RESTRICTED", "RESTRICTED", "a10", false),
    ("NAME_COL_PDB_APP_ROOT", "APP|ROOT", "a4", true),
    ("NAME_COL_PDB_APP_PDB", "APP|PDB", "a3", true),
    ("NAME_COL_PDB_APP_SEED", "APP|SEED", "a4", true),
    ("NAME_COL_PDB_PROXY_PDB", "PXY|PDB", "a3", true),
    ("NAME_COL_PDBD_NAME", "CON_NAME", "a28", true),
    ("NAME_COL_PDBD_CON_ID", "CONID", "9999", false),
    ("NAME_COL_PDB_APP_ROOT_CLONE", "APP|ROOT|CLONE", "a5", true),
    ("NAME_COL_PDBD_RESTRICTED", "REST", "a4", false),
    ("NAME_COL_PDB_APP_ROOT_CON_ID", "APP|ROOT|CONID", "9999", false),
    ("NAME_COL_PDB_CLOUD_IDENTITY", "CLOUD IDENTITY", "", false),
];

impl Columns {
    /// The definitions that exist from the start.
    pub fn built_in() -> Columns {
        let given = |t: &str| (!t.is_empty()).then(|| t.to_string());
        let specs = |table: &[(&str, &str, &str, bool)], hidden| -> Vec<ColumnSpec> {
            let spec = |&(name, heading, format, words): &(&str, &str, &str, bool)| ColumnSpec {
                heading: given(heading),
                format: given(format),
                wrap: words.then_some(Wrap::Word),
                hidden,
                ..ColumnSpec::new(name)
            };
            table.iter().map(spec).collect()
        };
        Columns { list: [specs(BUILT_IN, false), specs(NEWER, true)].concat() }
    }

    /// The definition for a column, whether it is on or not.
    fn find(&self, name: &str) -> Option<&ColumnSpec> {
        self.list.iter().find(|c| c.answers_to(name))
    }

    /// The definition that applies to a column of a query.
    pub fn active(&self, name: &str) -> Option<&ColumnSpec> {
        self.find(name).filter(|c| c.on)
    }

    fn put(&mut self, spec: ColumnSpec) {
        match self.list.iter_mut().find(|c| c.name.eq_ignore_ascii_case(&spec.name)) {
            Some(c) => *c = spec,
            None => self.list.insert(0, spec),
        }
    }

    fn remove(&mut self, name: &str) {
        self.list.retain(|c| !c.answers_to(name));
    }
}

impl SqlPlus {
    /// `COLUMN [name [option ...]]`
    pub fn column(&mut self, args: &str) -> Outcome {
        self.define_column("COLUMN", args)
    }

    /// `ATTRIBUTE [type.attribute [option ...]]`
    pub fn attribute(&mut self, args: &str) -> Outcome {
        self.define_column("ATTRIBUTE", args)
    }

    fn table(&mut self, kind: &str) -> &mut Columns {
        if kind == "COLUMN" {
            &mut self.columns
        } else {
            &mut self.attributes
        }
    }

    fn define_column(&mut self, kind: &'static str, args: &str) -> Outcome {
        let separator = self.settings.heading_separator;
        let mut words = Words::new(args);
        let Some(name) = words.next()?.map(|w| w.text) else {
            let all: Vec<String> = self.table(kind).list.iter().filter(|c| !c.hidden).map(|c| c.show(kind, separator)).collect();
            if all.is_empty() && kind == "COLUMN" {
                return Err(sp2!(45, "* no COLUMN defined").into());
            }
            let last = if kind == "COLUMN" { "" } else { "\n" };
            if !all.is_empty() {
                self.out.message(&(all.join("\n\n") + last));
            }
            return Ok(());
        };
        if name == "?" {
            return Err(sp2!(176, "Option ? is invalid").into());
        }
        let known = self.table(kind).find(&name).cloned();
        if words.is_empty() {
            let spec = known.ok_or_else(|| sp2!(46, "{kind} '{name}' not defined"))?;
            self.out.message(&spec.show(kind, separator));
            return Ok(());
        }
        let mut spec = known.map_or_else(|| ColumnSpec::new(&name), |c| ColumnSpec { hidden: false, ..c });
        if self.column_options(kind, &mut spec, &mut words)? {
            self.table(kind).put(spec);
        } else {
            self.table(kind).remove(&name);
        }
        Ok(())
    }

    /// Reads the options. The result tells whether the definition is kept.
    fn column_options(&mut self, kind: &'static str, spec: &mut ColumnSpec, words: &mut Words) -> Outcome<bool> {
        #[derive(Clone, Copy)]
        enum Option {
            On(bool),
            Clear,
            Default,
            Heading,
            Format,
            Null,
            Justify,
            Wrap(Wrap),
            Print(bool),
            Alias,
            FoldBefore,
            FoldAfter,
            NewLine,
            Like,
            OldValue,
            NewValue,
            EntityMap,
            Ignored,
        }
        const JUSTIFICATIONS: &[(Keyword, Justify)] = &[
            (Keyword("left", 1), Justify::Left),
            (Keyword("right", 1), Justify::Right),
            (Keyword("centre", 1), Justify::Center),
            (Keyword("center", 1), Justify::Center),
        ];
        const OPTIONS: &[(Keyword, Option)] = &[
            (Keyword("heading", 3), Option::Heading),
            (Keyword("format", 3), Option::Format),
            (Keyword("null", 3), Option::Null),
            (Keyword("justify", 3), Option::Justify),
            (Keyword("wrapped", 3), Option::Wrap(Wrap::Character)),
            (Keyword("word_wrapped", 3), Option::Wrap(Wrap::Word)),
            (Keyword("truncated", 3), Option::Wrap(Wrap::Truncate)),
            (Keyword("print", 3), Option::Print(true)),
            (Keyword("noprint", 5), Option::Print(false)),
            (Keyword("alias", 3), Option::Alias),
            (Keyword("clear", 3), Option::Clear),
            (Keyword("default", 3), Option::Default),
            (ON, Option::On(true)),
            (OFF, Option::On(false)),
            (Keyword("fold_before", 6), Option::FoldBefore),
            (Keyword("fold_after", 6), Option::FoldAfter),
            (Keyword("newline", 4), Option::NewLine),
            (Keyword("like", 0), Option::Like),
            (Keyword("temporary", 4), Option::Ignored),
            (Keyword("possibly", 4), Option::Ignored),
            (Keyword("old_value", 5), Option::OldValue),
            (Keyword("new_value", 5), Option::NewValue),
            (Keyword("entmap", 4), Option::EntityMap),
        ];
        while let Some(w) = words.next()? {
            let option = lookup(OPTIONS, &w.text).ok_or_else(|| sp2!(158, "unknown {kind} option \"{}\"", w.text))?;
            let mut text =
                || words.next().and_then(|w| w.map(|w| w.text).ok_or_else(|| sp2!(311, "string expected but not found")));
            match option {
                Option::On(on) => spec.on = on,
                Option::Clear => return Ok(false),
                Option::Default => *spec = ColumnSpec::new(&spec.name),
                Option::Heading => spec.heading = Some(text()?),
                Option::Null => spec.null = Some(text()?),
                Option::Alias => spec.alias = Some(text()?),
                Option::OldValue => spec.old_value = Some(text()?),
                Option::NewValue => spec.new_value = Some(text()?),
                Option::Format => {
                    let model = text()?;
                    if !model.is_empty() && Format::parse(&model).is_none() {
                        return Err(sp2!(246, "Illegal FORMAT string \"{model}\"").into());
                    }
                    spec.format = Some(model).filter(|m| !m.is_empty());
                }
                Option::Justify => {
                    let word = text()?;
                    spec.justify =
                        Some(lookup(JUSTIFICATIONS, &word).ok_or_else(|| sp2!(158, "unknown {kind} JUSTIFY option \"{word}\""))?);
                }
                Option::Wrap(w) => spec.wrap = Some(w),
                Option::Print(p) => spec.print = Some(p),
                Option::FoldBefore => spec.fold_before = true,
                Option::FoldAfter => spec.fold_after = true,
                Option::NewLine => spec.new_line = true,
                Option::Like => {
                    let other = text()?;
                    let model = self.table(kind).find(&other).ok_or_else(|| sp2!(52, "like {kind} '{other}' not defined"))?;
                    *spec = ColumnSpec { name: spec.name.clone(), ..model.clone() };
                }
                Option::EntityMap => {
                    spec.entity_map = Some(match text()? {
                        w if ON.matches(&w) => true,
                        w if OFF.matches(&w) => false,
                        _ => return Err(sp2!(265, "entmap must be set ON or OFF").into()),
                    });
                }
                Option::Ignored => {}
            }
        }
        Ok(true)
    }
}
