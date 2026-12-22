//! Simple Oracle Document Access: collections of JSON documents without SQL (servers from 18c on).
//!
//! The original client drives SODA by calling the package `DBMS_SODA` on the server, and so does
//! this module. The user needs the role `SODA_APP`. Changes belong to the current transaction.
//!
//! ```no_run
//! # fn main() -> oraclient::Result<()> {
//! # let conn = oraclient::Connection::connect("u", "p", "h/s")?;
//! use oraclient::Json;
//! let people = conn.soda().create_collection("people", None)?;
//! let key = people.insert(&Json::object([("name", "Ada")]).into())?.key;
//! for d in people.find().filter(&r#"{"name": {"$startsWith": "A"}}"#.parse()?).documents()? {
//!     println!("{} {}", d.key, d.json()?["name"]);
//! }
//! people.find().key(&key).remove()?;
//! conn.commit()?;
//! # Ok(()) }
//! ```
use crate::connection::Connection;
use crate::error::{Error, Result};
use crate::statement::{Bind, Cursor, Dir, Executed, Named};
use crate::types::{Json, SqlType, Timestamp, Value};

/// A document with its properties. Those set by the server are empty in new documents.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Document {
    /// Key within the collection. Set it only for collections whose keys the client assigns.
    pub key: String,
    /// JSON, or bytes of another media type.
    pub content: Value,
    /// `application/json` unless the collection stores media types.
    pub media_type: String,
    pub version: String,
    pub created_on: Option<Timestamp>,
    pub last_modified: Option<Timestamp>,
}

impl Document {
    /// A document that is not JSON, for collections with a media type column.
    pub fn media(content: Vec<u8>, media_type: &str) -> Document {
        Document { content: Value::Bytes(content), media_type: media_type.into(), ..Default::default() }
    }
    pub fn with_key(mut self, key: &str) -> Document {
        self.key = key.into();
        self
    }
    pub fn json(&self) -> Result<Json> {
        self.content.get()
    }
}

impl From<Json> for Document {
    fn from(v: Json) -> Document {
        Document { content: Value::Json(v), ..Default::default() }
    }
}

type Binds = Vec<(String, Bind)>;

fn named(name: &str, b: Bind) -> (String, Bind) {
    (name.into(), b)
}

/// Access to the document collections of the user, from [`Connection::soda`].
#[derive(Debug, Clone)]
pub struct Soda(Connection);

impl Connection {
    /// Document collections of this user.
    pub fn soda(&self) -> Soda {
        Soda(self.clone())
    }
}

fn varchar(s: &str) -> Bind {
    Bind::typed(s, SqlType::Varchar)
}
fn out_text() -> Bind {
    Bind::out_sized(SqlType::Varchar, 4000)
}

impl Soda {
    /// Creates a collection, or opens it if it exists with the same metadata. This commits.
    ///
    /// The metadata describe the table behind the collection, see "SODA Collection Metadata
    /// Components" in Oracle's documentation; the default is a table of the collection's name with
    /// generated keys.
    pub fn create_collection(&self, name: &str, metadata: Option<&Json>) -> Result<Collection> {
        self.collection("dbms_soda.create_collection(:name, :arg)", name, metadata.map(|m| self.0.json_text(m)))?.ok_or_else(|| Error::proto("the server created no collection"))
    }
    /// Opens a collection; `None` if there is none of that name.
    pub fn open_collection(&self, name: &str) -> Result<Option<Collection>> {
        self.collection("dbms_soda.open_collection(:name)", name, None)
    }
    fn collection(&self, call: &str, name: &str, metadata: Option<String>) -> Result<Option<Collection>> {
        let sql = format!("declare c soda_collection_t; begin c := {call}; if c is not null then :meta := c.get_metadata; end if; end;");
        let mut binds = vec![varchar(name)];
        if call.contains(":arg") {
            binds.push(Bind::typed(metadata, SqlType::Varchar));
        }
        binds.push(Bind::out(SqlType::Clob));
        let i = binds.len() - 1;
        let meta: Option<Json> = self.0.execute(&sql, &binds)?.out::<Option<Json>>(i)?;
        meta.map(|metadata| Ok(Collection { conn: self.0.clone(), name: name.into(), table: Table::new(&metadata)?, metadata })).transpose()
    }
    /// Names of the collections in alphabetical order, from `start` on.
    pub fn collection_names(&self, start: &str) -> Result<Vec<String>> {
        let sql = "declare l soda_collname_list_t; s clob := '['; begin l := dbms_soda.list_collection_names;
                   if l is not null then for i in 1 .. l.count loop
                     s := s || case when i > 1 then ',' end || '\"' || replace(replace(l(i), '\\', '\\\\'), '\"', '\\\"') || '\"';
                   end loop; end if; :names := s || ']'; end;";
        let names: Json = self.0.execute(sql, &[&Bind::out(SqlType::Clob)])?.out(0)?;
        let mut v: Vec<String> = names.items().iter().filter_map(Json::as_str).filter(|n| *n >= start).map(str::to_string).collect();
        v.sort();
        Ok(v)
    }
    /// Drops a collection with its documents; false if there was none. Fails while there are
    /// uncommitted changes to it.
    pub fn drop_collection(&self, name: &str) -> Result<bool> {
        self.0.execute("begin :n := dbms_soda.drop_collection(:name); end;", &(Bind::out(SqlType::Number), varchar(name)))?.out::<bool>(0)
    }
}

/// Type of the content column. The parameter of the document constructor has to fit it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Content {
    Blob,
    Clob,
    Varchar,
    Json,
}

impl Content {
    fn bind(self, v: &Value) -> Result<(Bind, &'static str)> {
        let text = || -> Result<String> { Ok(v.get::<Json>()?.to_string()) };
        Ok(match (self, v) {
            (Content::Blob, Value::Bytes(b)) => (Bind::typed(b.clone(), SqlType::Blob), "b_content => :content"),
            (_, Value::Bytes(_)) => return Err(Error::Usage("this collection only holds JSON".into())),
            (Content::Blob, _) => (Bind::typed(text()?.into_bytes(), SqlType::Blob), "b_content => :content"),
            (Content::Clob, _) => (Bind::typed(v.get::<Json>()?, SqlType::Clob), "c_content => :content"),
            (Content::Varchar, _) => (Bind::typed(v.get::<Json>()?, SqlType::Varchar), "v_content => :content"),
            (Content::Json, _) => (Bind::typed(v.get::<Json>()?, SqlType::Json), "j_content => :content"),
        })
    }
    /// PL/SQL type for one document of a group, and the document made from the text in `t(i)`.
    fn group_item(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Content::Blob => ("blob", "utl_raw.cast_to_raw(convert(t(i), 'AL32UTF8'))", "b_content"),
            Content::Clob => ("clob", "t(i)", "c_content"),
            Content::Varchar => ("varchar2(32767)", "t(i)", "v_content"),
            Content::Json => ("json", "json(t(i))", "j_content"),
        }
    }
}

/// Where the documents are, taken from the metadata.
#[derive(Debug, Clone)]
struct Table {
    name: String,
    key: String,
    content: Content,
    /// Select list for the properties of a document.
    columns: String,
}

impl Table {
    fn new(m: &Json) -> Result<Table> {
        let quote = |s: &str| format!("\"{}\"", s.replace('"', ""));
        let column = |k: &str| m[k]["name"].as_str().map(quote);
        let missing = || Error::proto("collection metadata without table or columns");
        let table = m["tableName"].as_str().or(m["viewName"].as_str()).ok_or_else(missing)?;
        let name = match m["schemaName"].as_str() {
            Some(s) => format!("{}.{}", quote(s), quote(table)),
            None => quote(table),
        };
        let key = column("keyColumn").ok_or_else(missing)?;
        let content = column("contentColumn").ok_or_else(missing)?;
        let or_null = |k: &str| column(k).map_or("null".into(), |c| format!("t.{c}"));
        let columns = format!(
            "to_char(t.{key}), {}, {}, to_char({}), {}, {}",
            format_args!("t.{content}"),
            or_null("mediaTypeColumn"),
            or_null("versionColumn"),
            or_null("creationTimeColumn"),
            or_null("lastModifiedColumn")
        );
        let content = match m["contentColumn"]["sqlType"].as_str() {
            None | Some("BLOB") => Content::Blob,
            Some("CLOB" | "NCLOB") => Content::Clob,
            Some("JSON") => Content::Json,
            Some(_) => Content::Varchar,
        };
        Ok(Table { name, key, content, columns })
    }
}

/// A collection of documents.
#[derive(Debug, Clone)]
pub struct Collection {
    conn: Connection,
    name: String,
    metadata: Json,
    table: Table,
}

const NEW: &str = "soda_document_t(key => :key, {}, media_type => :media)";
/// Longest text of a document that travels in an array together with others.
const SMALL: usize = 8000;

impl Collection {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn metadata(&self) -> &Json {
        &self.metadata
    }

    /// Runs statements with this collection opened as `c`.
    fn run(&self, declare: &str, body: &str, binds: Binds) -> Result<Executed> {
        let sql = format!("declare c soda_collection_t := dbms_soda.open_collection(:coll); {declare} begin if c is null then raise_application_error(-20000, 'the collection does not exist'); end if; {body} end;");
        self.conn.execute(&sql, &Named([vec![named("coll", varchar(&self.name))], binds].concat()))
    }

    fn document_binds(&self, d: &Document) -> Result<(String, Binds)> {
        let (content, parameter) = self.table.content.bind(&d.content)?;
        Ok((NEW.replace("{}", parameter), vec![named("key", varchar(&d.key)), named("content", content), named("media", varchar(if d.media_type.is_empty() { "application/json" } else { &d.media_type }))]))
    }

    /// Stores a new document and returns it with key, version and times.
    pub fn insert(&self, d: &Document) -> Result<Document> {
        let (new, mut binds) = self.document_binds(d)?;
        binds.push(named("newkey", out_text()));
        let r = self.run("d soda_document_t;", &format!("d := c.insert_one_and_get({new}); if d is not null then :newkey := d.get_key; end if;"), binds)?;
        let key: Option<String> = r.out("newkey")?;
        let key = key.ok_or_else(|| Error::proto("the server stored no document"))?;
        self.find().key(&key).one()?.ok_or_else(|| Error::proto("the new document cannot be found"))
    }

    /// Stores many documents and returns their keys. Small JSON documents travel in groups.
    pub fn insert_many(&self, docs: &[Document]) -> Result<Vec<String>> {
        let mut keys = Vec::with_capacity(docs.len());
        let mut texts: Vec<String> = Vec::new();
        for d in docs {
            let text = match &d.content {
                Value::Bytes(_) => None,
                v if d.key.is_empty() && d.media_type.is_empty() => Some(self.conn.json_text(&v.get()?)).filter(|t| t.len() <= SMALL),
                _ => None,
            };
            match text {
                Some(t) => {
                    texts.push(t);
                    if texts.len() == 200 {
                        keys.extend(self.insert_texts(std::mem::take(&mut texts))?);
                    }
                }
                None => {
                    // Keeps the order of the keys.
                    keys.extend(self.insert_texts(std::mem::take(&mut texts))?);
                    keys.push(self.insert(d)?.key);
                }
            }
        }
        keys.extend(self.insert_texts(texts)?);
        Ok(keys)
    }
    fn insert_texts(&self, texts: Vec<String>) -> Result<Vec<String>> {
        if texts.is_empty() {
            return Ok(vec![]);
        }
        let n = texts.len() as u32;
        let keys = Bind::array(SqlType::Varchar, Vec::<String>::new(), n).with_dir(Dir::Out).with_size(255);
        let (ty, value, parameter) = self.table.content.group_item();
        let declare = format!("x {ty}; type texts is table of varchar2(32767) index by binary_integer; type keys is table of varchar2(255) index by binary_integer; t texts := :texts; k keys;");
        let body = format!("for i in 1 .. t.count loop x := {value}; k(i) := c.insert_one_and_get(soda_document_t({parameter} => x)).get_key; end loop; :keys := k;");
        self.run(&declare, &body, vec![named("texts", Bind::array(SqlType::Varchar, texts, n)), named("keys", keys)])?.out_all("keys")
    }

    /// Selects documents for reading, replacing or removing.
    pub fn find(&self) -> Find<'_> {
        Find { c: self, keys: None, filter: None, version: None, skip: None, limit: None }
    }

    /// Creates an index from its JSON specification, which contains the name. This commits.
    pub fn create_index(&self, specification: &Json) -> Result<()> {
        self.run("n number;", "n := c.create_index(:spec);", vec![named("spec", varchar(&self.conn.json_text(specification)))]).map(drop)
    }
    /// Drops an index; false if there was none. This commits.
    pub fn drop_index(&self, name: &str) -> Result<bool> {
        self.run("", "if c.drop_index(:name) = 1 then :n := 1; else :n := 0; end if;", vec![named("name", varchar(name)), named("n", Bind::out(SqlType::Number))])?.out("n")
    }
    /// Structure of all documents as collected by a search index with `"dataguide": "on"`.
    pub fn data_guide(&self) -> Result<Option<Json>> {
        self.run("", ":guide := c.get_data_guide;", vec![named("guide", Bind::out(SqlType::Clob))])?.out("guide")
    }
}

/// Selection of documents. Conditions are combined.
#[derive(Debug, Clone)]
#[must_use]
pub struct Find<'a> {
    c: &'a Collection,
    keys: Option<Vec<String>>,
    filter: Option<String>,
    version: Option<String>,
    skip: Option<u64>,
    limit: Option<u64>,
}

impl Find<'_> {
    pub fn key(self, key: &str) -> Self {
        self.keys([key])
    }
    pub fn keys<K: Into<String>>(mut self, keys: impl IntoIterator<Item = K>) -> Self {
        self.keys = Some(keys.into_iter().map(Into::into).collect());
        self
    }
    /// Query by example, e.g. `{"age": {"$gt": 30}}`, or `{"$query": …, "$orderby": …}`.
    pub fn filter(mut self, qbe: &Json) -> Self {
        self.filter = Some(self.c.conn.json_text(qbe));
        self
    }
    /// Only a document that still has this version, together with [`Find::key`].
    pub fn version(mut self, v: &str) -> Self {
        self.version = Some(v.into());
        self
    }
    pub fn skip(mut self, n: u64) -> Self {
        self.skip = Some(n);
        self
    }
    pub fn limit(mut self, n: u64) -> Self {
        self.limit = Some(n);
        self
    }

    /// The operation as PL/SQL declarations and expression with its binds.
    fn operation(&self) -> (String, String, Binds) {
        let (mut declare, mut e, mut binds) = (String::new(), String::from("c.find()"), Binds::new());
        match self.keys.as_deref() {
            Some([k]) => {
                e += ".key(:key1)";
                binds.push(named("key1", varchar(k)));
            }
            Some(k) => {
                let names: Vec<String> = (1..=k.len()).map(|i| format!(":key{i}")).collect();
                declare = format!("kl soda_key_list_t := soda_key_list_t({}); ", names.join(", "));
                e += ".keys(kl)";
                binds.extend(k.iter().enumerate().map(|(i, k)| (format!("key{}", i + 1), varchar(k))));
            }
            None => {}
        }
        for (method, v) in [("filter", &self.filter), ("version", &self.version)] {
            if let Some(v) = v {
                e += &format!(".{method}(:{method})");
                binds.push(named(method, varchar(v)));
            }
        }
        for (method, v) in [("skip", self.skip), ("limit", self.limit)] {
            if let Some(v) = v {
                e += &format!(".{method}(:{method}1)");
                binds.push((format!("{method}1"), Bind::typed(v, SqlType::Number)));
            }
        }
        (declare, e, binds)
    }
    fn nothing(&self) -> bool {
        self.keys.as_ref().is_some_and(Vec::is_empty)
    }

    /// Reads the documents in batches.
    pub fn documents(&self) -> Result<Vec<Document>> {
        self.each(|d| Ok(Some(d)))
    }
    /// Calls `f` for each document and collects what it returns.
    pub fn each<T>(&self, mut f: impl FnMut(Document) -> Result<Option<T>>) -> Result<Vec<T>> {
        if self.nothing() {
            return Ok(vec![]);
        }
        // The operation finds the keys; the rows then come from the table in one cursor, which
        // spares a call for each document.
        let (declare, e, mut binds) = self.operation();
        let t = &self.c.table;
        let sql = format!("select {} from (select column_value k, rownum r from table(:1)) f join {} t on t.{} = f.k order by f.r", t.columns, t.name, t.key);
        let body = format!(
            "u := {e}.get_cursor; while u.has_next loop d := u.next; exit when d is null; k.extend; k(k.count) := d.get_key; end loop; b := u.close; open :rows1 for '{}' using k;",
            sql.replace('\'', "''")
        );
        binds.push(named("rows1", Bind::out(SqlType::Cursor)));
        let r = self.c.run(&format!("{declare} u soda_cursor_t; d soda_document_t; b boolean; k soda_key_list_t := soda_key_list_t();"), &body, binds)?;
        let mut out = Vec::new();
        for row in r.out::<Cursor>("rows1")?.rows() {
            let row = row?;
            let content = match row.get::<Value>(1)? {
                Value::Lob(l) if l.is_text() => Value::Text(l.read_to_string()?),
                Value::Lob(l) => Value::Bytes(l.read_to_vec()?),
                v => v,
            };
            let media: Option<String> = row.get(2)?;
            let media_type = media.unwrap_or_else(|| "application/json".into());
            let content = if media_type == "application/json" { Value::Json(content.get()?) } else { content };
            let version: Option<String> = row.get(3)?;
            let d = Document { key: row.get(0)?, content, media_type, version: version.unwrap_or_default(), created_on: row.get(4)?, last_modified: row.get(5)? };
            out.extend(f(d)?);
        }
        Ok(out)
    }
    /// The first document.
    pub fn one(&self) -> Result<Option<Document>> {
        let mut f = self.clone();
        // The server takes no limit together with a key.
        if f.keys.is_none() {
            f.limit = Some(1);
        }
        Ok(f.documents()?.into_iter().next())
    }
    pub fn count(&self) -> Result<u64> {
        if self.nothing() {
            return Ok(0);
        }
        let (declare, e, mut binds) = self.operation();
        binds.push(named("n", Bind::out(SqlType::Number)));
        self.c.run(&declare, &format!(":n := {e}.count;"), binds)?.out("n")
    }
    /// Removes the documents and returns their number.
    pub fn remove(&self) -> Result<u64> {
        if self.nothing() {
            return Ok(0);
        }
        let (declare, e, mut binds) = self.operation();
        binds.push(named("n", Bind::out(SqlType::Number)));
        self.c.run(&declare, &format!(":n := {e}.remove;"), binds)?.out("n")
    }
    /// Replaces the document selected by a key, and perhaps version; false if there is none.
    pub fn replace(&self, d: &Document) -> Result<bool> {
        if !matches!(self.keys.as_deref(), Some([_])) {
            return Err(Error::Usage("select the document to replace by its key".into()));
        }
        let (declare, e, mut binds) = self.operation();
        // The key stays; the one of the new document is ignored by the server.
        let (new, more) = self.c.document_binds(&Document { key: String::new(), ..d.clone() })?;
        binds.extend(more);
        binds.push(named("n", Bind::out(SqlType::Number)));
        self.c.run(&declare, &format!(":n := {e}.replace_one({new});"), binds)?.out("n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_from_metadata() {
        let m = r#"{"schemaName":"S","tableName":"t\"x","keyColumn":{"name":"ID"},"contentColumn":{"name":"DOC"},"versionColumn":{"name":"V"}}"#;
        let t = Table::new(&m.parse().unwrap()).unwrap();
        assert_eq!((t.name.as_str(), t.key.as_str()), ("\"S\".\"tx\"", "\"ID\""));
        assert_eq!(t.columns, "to_char(t.\"ID\"), t.\"DOC\", null, to_char(t.\"V\"), null, null");
        assert!(Table::new(&Json::Null).is_err());
    }
}
