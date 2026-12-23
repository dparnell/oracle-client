# SQL\*Plus in Rust

A complete SQL\*Plus, written with the crate [`oraclient`](../../README.md). It needs neither Oracle's client nor Java: one program file is enough.

It has the commands, abbreviations, settings, prompts, messages and report layout of release 11.2.0.4, and the features that later releases up to 21 added.
Existing scripts should run unchanged and print the same. Where they do not, see [Differences](#differences-from-the-original).

1. [Building and starting](#building-and-starting) · 2. [Logging on](#logging-on) · 3. [Entering commands](#entering-commands) ·
4. [Commands](#commands) · 5. [Settings](#settings) · 6. [Reports](#reports) · 7. [Output for other programs](#output-for-other-programs) ·
8. [Variables](#variables) · 9. [Scripts](#scripts) · 10. [Tuning](#tuning) · 11. [Administration](#administration) ·
12. [Differences](#differences-from-the-original) · 13. [The code](#the-code)

## Building and starting

From the directory of the crate:

```powershell
cargo build --release --example sqlplus
```

The program is then `target/release/examples/sqlplus` (`sqlplus.exe` on Windows). It can be copied anywhere. Add `--features tls` for encrypted `tcps://`
connections.

To build and start it in one step, put its arguments after `--`:

```powershell
cargo run --release --example sqlplus -- /nolog
```

```text
sqlplus [option ...] [logon | /nolog] [@script [argument ...]]
```

| option | |
|---|---|
| `-H`, `-HELP` | shows how the program is called |
| `-V`, `-VERSION` | shows the version, which is that of the original: 11.2.0.4.0 |
| `-S`, `-SILENT` | no banner and no prompts, for use in other programs |
| `-L`, `-LOGON` | gives up after one failed logon instead of asking twice more |
| `-R n`, `-RESTRICT n` | forbids commands: 1 is `EDIT` and `HOST`; 2 also `SAVE`, `SPOOL` and `STORE`; 3 also `GET` and `START` |
| `-M "options"`, `-MARKUP "options"` | starts with `SET MARKUP options`, for example `-M "CSV ON"` |
| `-F`, `-FAST` | starts with the settings under [Tuning](#tuning) |
| `-C version`, `-COMPATIBILITY version` | sets `SQLPLUSCOMPATIBILITY` |
| `-NOLOGINTIME` | does not tell when the user logged on last |
| `-PRELIM` | makes a preliminary connection, for an instance that hangs |

Options may be written in upper or lower case, but only in the two forms shown.

### Environment

| variable | |
|---|---|
| `TNS_ADMIN` | directory of `tnsnames.ora` and `sqlnet.ora`; after it `ORACLE_HOME/network/admin` is searched |
| `LOCAL` (Windows), `TWO_TASK` (elsewhere) | what to connect to if the logon does not say |
| `SQLPATH`, or `ORACLE_PATH` if that is not set | directories with scripts |
| `ORACLE_HOME` | location of `sqlplus/admin/glogin.sql` |
| `NLS_LANG`, `ORA_SDTZ`, `ORA_EDITION` | language and territory, time zone and edition of the session |

## Logging on

```text
user[/password][@identifier] [AS privilege] [EDITION=name]
```

The *identifier* is an alias in `tnsnames.ora`, `host[:port]/service`, or a whole `(DESCRIPTION=…)`. All forms are in the
[user guide](../../docs/guide.md#easy-connect). The *privilege* is `SYSDBA`, `SYSOPER`, `SYSASM`, `SYSBACKUP`, `SYSDG`, `SYSKM` or `SYSRAC`. Proxy users are
written `proxy[client]`, and `/` leaves authentication to the environment. Put a password with `@` or `/` in double quotes.

What is missing is asked for:

```text
sqlplus scott@//localhost:1521/XEPDB1

Enter password:
```

**Keep passwords off the command line.** Other users of the computer may see it, and shells remember it. Let the program ask, or start with `/nolog` and
connect in the program. Without further settings the connection is not encrypted; the password is never sent in the clear, but data is. See
[Protecting the connection](../../docs/guide.md#protecting-the-connection).

An expired password can be changed while logging on. If the first logon fails for good, the exit status is 1.

### Profiles

After each logon, and at the start with `/nolog`, `glogin.sql` runs and then `login.sql`, which is looked for in the working directory and in `SQLPATH`. Set
your preferences there:

```sql
set linesize window
set sqlprompt "_user@_connect_identifier> "
define _editor = "code --wait"
```

## Entering commands

There are three kinds:

| | ends with |
|---|---|
| SQL statements | `;` at the end of a line, or `/` on a line of its own |
| PL/SQL: `BEGIN`, `DECLARE`, `CREATE PROCEDURE`, `FUNCTION`, `PACKAGE`, `TRIGGER`, `TYPE` | `/` on a line of its own |
| SQL\*Plus commands | the end of the line, unless it ends with a hyphen; a semicolon is ignored |

- An empty line ends the entry of an SQL statement without executing it, unless `SQLBLANKLINES` is on. So does `.` for both languages.
- The last statement stays in the *SQL buffer*. `/` executes it again, `LIST` shows it, and `EDIT` opens it in an [editor](#editing).
- `#` in front of a SQL\*Plus command executes it in the middle of a statement.
- `--`, `/* … */` and `REMARK` are comments.
- `@name` starts a script, `$command` runs a command of the operating system, `?topic` asks for help.
- Ctrl+C cancels the running statement. At a prompt it ends the program.

```text
SQL> select ename, sal
  2  from emp
  3  where deptno = 10;
```

## Commands

Letters in brackets may be left out: `COL[UMN]` can be written `col`, `colu`, `colum` or `column`.

### SQL buffer

| command | |
|---|---|
| `L[IST] [n \| n m \| * \| LAST]` | shows lines; `*` is the current one, and a range may use any of the three: `list 2 last` |
| `n [text]` | makes line *n* the current one, or replaces it with the text; `0 text` puts the text before the first line |
| `A[PPEND] text` | adds the text to the current line |
| `C[HANGE] /old[/new[/]]` | replaces the first occurrence in the current line; any character may take the place of `/`, and `...` in *old* stands for any text |
| `I[NPUT] [text]` | adds a line after the current one, or lines until an empty one |
| `DEL [n \| n m \| * \| LAST]` | deletes lines |
| `/` | executes the buffer |
| `R[UN]` | shows and executes the buffer |
| `ED[IT] [file]` | edits the buffer or a file with the program in the variable `_EDITOR` |
| `SAV[E] file [CRE[ATE] \| REP[LACE] \| APP[END]]` | writes the buffer to a file, `.sql` by default |
| `GET file [LIST \| NOLIST]` | reads a file into the buffer |
| `HIST[ORY]` | the commands typed so far, see [below](#history) |

### Editing

`EDIT` writes the buffer to `afiedt.buf` in the working directory (`SET EDITFILE` names another file), waits for the editor to end, and reads the file back.
The statement is shown but not executed; `/` does that. `EDIT name` opens `name.sql` and leaves the buffer alone: run the file with `@name`.

The variable `_EDITOR` contains the command that starts the editor, by default Notepad on Windows and `ed` elsewhere. An editor that returns at once needs an
option to wait:

```sql
define _editor = "code --wait"
```

```text
SQL> select ename
  2  from emp
  3
SQL> edit
Wrote file afiedt.buf

  1  select ename, sal
  2* from emp
SQL> /
```

### Executing

| command | |
|---|---|
| `EXEC[UTE] statement` | executes one PL/SQL statement |
| `XQUERY expression` | evaluates an XQuery expression; ends with `/` |
| `COPY [FROM logon] [TO logon] {APPEND \| CREATE \| INSERT \| REPLACE} table [(column, …)] USING query` | copies rows between databases |

`COPY` needs `FROM`, `TO` or both; the other side is the current connection. `APPEND` creates the table if it is missing, `INSERT` does not, `CREATE` fails if it
is there. **`REPLACE` drops it first.** The command itself has to be on one line, or continued with hyphens:

```text
copy from scott@hr1 create emp2 -
  using select * from emp where deptno = 10
```

### Looking at the database

| command | |
|---|---|
| `DESC[RIBE] [schema.]object[@link]` | columns of tables and views, arguments of subprograms, attributes and methods of types |
| `SHO[W] setting …` | one or more settings; `SHOW ALL` shows all |
| `SHOW ERR[ORS] [kind [schema.]name]` | compilation errors, without arguments those of what was compiled last |
| `SHOW PARAMETER[S] [text]`, `SHOW SPPARAMETER[S] [text]` | initialization parameters whose name contains the text |
| `SHOW RECYC[LEBIN] [name]` | dropped tables that can be restored |
| `SHOW USER`, `RELEASE`, `EDITION`, `SQLCODE`, `SGA` | the session, the server and the last error |
| `SHOW PDBS`, `PDBDETAILS`, `CON_NAME`, `CON_ID`, `CLOUD_IDENTITY` | containers, since 12c |

### Reports and output

| command | |
|---|---|
| `COL[UMN] [name [option …]]` | how a column is shown, see [Reports](#reports) |
| `BRE[AK] [ON column \| ROW \| REPORT [SKI[P] n \| PAGE] [DUP[LICATES]] …]` | groups of rows |
| `COMP[UTE] [function [LAB[EL] text] … OF column … ON column \| ROW \| REPORT]` | sums and the like for these groups |
| `TTI[TLE]`, `BTI[TLE]` | text at the top and bottom of each page |
| `REPH[EADER]`, `REPF[OOTER]` | text before and after the report, on a page of its own with `PAGE` |
| `ATTR[IBUTE] [type.attribute [option …]]` | how an attribute of an object type is shown |
| `SPO[OL] [file [CRE[ATE] \| REP[LACE] \| APP[END]] \| OFF \| OUT]` | copies what is shown to a file, `.LST` by default; an existing file is replaced |
| `PRO[MPT] [text]` | shows a text |
| `NEWPAGE` | writes a form feed |
| `CL[EAR] option …` | forgets `BRE[AKS]`, `BUFF[ER]`, `COL[UMNS]`, `COMP[UTES]`, `SQL` or `TIMI[NG]`, or clears the `SCR[EEN]` |
| `TIMI[NG] [START [text] \| SHOW \| STOP]` | timers, which may be nested |

`BREAK`, `COMPUTE`, `COLUMN` and the titles show their definitions when they are used without arguments.

### Variables and scripts

| command | |
|---|---|
| `DEF[INE] [name [= text]]`, `UNDEF[INE] name …` | substitution variables |
| `ACC[EPT] name [NUM[BER] \| CHAR \| DATE \| BINARY_FLOAT \| BINARY_DOUBLE] [FOR[MAT] model] [DEF[AULT] text] [PROMPT text \| NOPR[OMPT]] [HIDE]` | asks for the value of one |
| `VAR[IABLE] [name [type] [= value]]`, `PRINT [name …]` | bind variables |
| `STA[RT] file [argument …]`, `@file`, `@@file` | runs a script; `@@` first looks beside the running script |
| `PAU[SE] [text]` | waits for the return key |
| `STORE SET file [CRE[ATE] \| REP[LACE] \| APP[END]]` | writes the settings to a script that restores them |
| `HO[ST] [command]` | runs a command of the operating system, or opens a shell |
| `WHENEVER SQLERROR …`, `WHENEVER OSERROR …` | what happens after errors, see [Scripts](#scripts) |
| `REM[ARK] text`, `DOC[UMENT]` | comments; the latter reaches to a line with `#` |
| `EXIT`, `QUIT` | ends the program, see [Scripts](#scripts) |

### Session

| command | |
|---|---|
| `CONN[ECT] [logon]` | ends the session, **committing its changes**, and starts another one |
| `DISC[ONNECT]` | commits and ends the session, not the program |
| `PASSW[ORD] [user]` | changes a password without showing it |
| `HELP [topic]` | texts from the table `SYSTEM.HELP`, if the database has it |

`STARTUP`, `SHUTDOWN`, `ARCHIVE LOG`, `RECOVER` and `ORADEBUG` are under [Administration](#administration).

### History

`SET HISTORY ON` keeps the last 100 commands, `SET HISTORY n` the last *n*. Only what is typed is kept, not the contents of scripts. `CONNECT` is left out
because it may contain a password.

| command | |
|---|---|
| `HIST[ORY]`, `HISTORY LIST` | shows the commands with their numbers |
| `HISTORY [n] RUN` | executes one again, by default the current one, which `HISTORY` marks with `*` |
| `HISTORY [n] EDIT` | changes one in the [editor](#editing); the result becomes a new entry |
| `HISTORY [n] DELETE`, `HISTORY CLEAR` | removes one or all |

## Settings

`SET name value` changes a setting, `SHOW name` shows it. One `SET` may change several: `set pagesize 50 linesize 120`. Values that contain blanks go in quotes.
Characters can be switched with `ON` and `OFF`.

### Layout

| setting | values (default) | |
|---|---|---|
| `LIN[ESIZE]` | 1–32767 (80), `WINDOW` | width of a line; `WINDOW` follows the size of the window, with `PAGESIZE` |
| `PAGES[IZE]` | 0–50000 (14) | lines on a page; 0 means no pages, headings or titles |
| `NEWP[AGE]` | 0–999 (1), `NONE` | empty lines before a page; 0 is a form feed |
| `HEA[DING]` | (`ON`) | headings of columns |
| `HEADS[EP]` | character (`\|`) | divides a heading into lines |
| `UND[ERLINE]` | character (`-`) | below the headings |
| `COLSEP` | text (blank) | between columns |
| `WRA[P]` | (`ON`) | wraps long values; `OFF` cuts them |
| `RECSEP` | (`WRAPPED`), `EACH`, `OFF` | after which rows a separating line follows |
| `RECSEPCHAR` | character (blank) | what it consists of |
| `NULL` | text (empty) | shown for null |
| `NUMF[ORMAT]` | [model](#numbers) (none) | format of numbers |
| `NUM[WIDTH]` | 2–50 (10) | width of numbers |
| `LONG` | 1–2000000000 (80) | characters shown of `LONG`, CLOB and XML values |
| `LONGC[HUNKSIZE]` | 1–2000000000 (80) | the most that one line of these is wide |
| `LOBOF[FSET]` | 1–2000000000 (1) | where the shown part of a LOB begins |
| `FULLCOL[NAME]` | (`OFF`) | shows long headings in full |
| `JSONPRINT` | (`NORMAL`), `PRETTY`, `ASCII` | form of values of the type JSON |
| `EMB[EDDED]` | (`OFF`) | begins a report anywhere on the page |
| `MARK[UP]` | see [below](#output-for-other-programs) | HTML or CSV |
| `SQLC[ASE]` | (`MIXED`), `UPPER`, `LOWER` | converts statements before they are executed |

### What is shown

| setting | values (default) | |
|---|---|---|
| `ECHO` | (`OFF`) | shows the commands of scripts |
| `FEED[BACK]` | 0–50000 (6), `ON`, `OFF`, `ONLY`, each with `SQL_ID` | the least number of rows that are counted; `ONLY` counts but does not show them |
| `ROWLI[MIT]` | 1–2000000000, (`OFF`) | the most rows that a query shows |
| `VER[IFY]` | (`ON`) | shows lines before and after variables are replaced |
| `TERM[OUT]` | (`ON`) | shows the output of scripts; spool files always get it |
| `SERVEROUT[PUT]` | `ON`, (`OFF`), `SIZE n`, `FORMAT` `WRAPPED`, (`WORD_WRAPPED`), `TRUNCATED` | shows `DBMS_OUTPUT` |
| `TIMI[NG]` | (`OFF`) | shows how long each statement took |
| `TI[ME]` | (`OFF`) | shows the time in the prompt |
| `AUTOT[RACE]` | `ON`, (`OFF`), `TRACE[ONLY]`, each with `EXPLAIN`, `STATISTICS` | see [Tuning](#tuning) |
| `AUTOP[RINT]` | (`OFF`) | shows bind variables after each block that uses them |
| `PAU[SE]` | (`OFF`), `ON`, text | waits before each page |
| `SHOW[MODE]` | (`OFF`), `BEFORE`, `AFTER`, `BOTH` | shows settings that are changed |
| `TRIM[OUT]`, `TRIMS[POOL]` | (`ON`), (`OFF`) | removes blanks at the end of lines, on the terminal and in spool files |
| `TAB` | (`ON`) | uses tabs for runs of blanks |
| `DESCR[IBE]` | `DEPTH` 1–50 (1) or `ALL`, `LINENUM` (`OFF`), `INDENT` (`ON`) | how deep `DESCRIBE` goes into object types |
| `COLINV[ISIBLE]`, `COLJSON` | (`OFF`) | `DESCRIBE` lists invisible columns, and marks those with JSON |

### Entering commands

| setting | values (default) | |
|---|---|---|
| `DEF[INE]` | character (`&`) | begins substitution variables; `OFF` leaves them alone |
| `CON[CAT]` | character (`.`) | ends the name of one |
| `ESC[APE]` | character (`OFF`, `\` when on) | takes the meaning from the next character |
| `SQLT[ERMINATOR]` | character (`;`) | ends a statement |
| `BLO[CKTERMINATOR]` | character (`.`) | ends the entry of a statement |
| `CMDS[EP]` | character (`OFF`, `;` when on) | separates commands on one line |
| `SQLPRE[FIX]` | character (`#`) | begins a command within a statement |
| `SQLBL[ANKLINES]` | (`OFF`) | allows empty lines in SQL statements |
| `SQLP[ROMPT]` | text (`SQL> `) | the prompt, which may contain variables |
| `SQLCO[NTINUE]` | text (`> `) | the prompt after a hyphen |
| `SQLN[UMBER]` | (`ON`) | line numbers as prompts of further lines |
| `EDITF[ILE]` | file (`afiedt.buf`) | in which `EDIT` puts the buffer |
| `SUF[FIX]` | text (`sql`) | extension of scripts |
| `HIST[ORY]` | 0–100000, `ON` (100), (`OFF`) | number of commands that are kept |
| `DOC[UMENT]` | (`ON`) | whether `DOCUMENT` works |

### Session and speed

| setting | values (default) | |
|---|---|---|
| `AUTO[COMMIT]` | (`OFF`), `ON`, *n* | commits after each or every *n*th statement |
| `EXITC[OMMIT]` | (`ON`) | whether `EXIT` commits or rolls back |
| `ARRAY[SIZE]` | 1–100000 (15) | rows that are fetched at once |
| `ROWPREF[ETCH]` | 1–32767 (1) | rows that come with the execution |
| `LOBPREF[ETCH]` | 0–32767 (0) | characters of LOBs that come with their row |
| `STATEMENTC[ACHE]` | 0–32767 (0) | statements that the server need not parse again |
| `COPYC[OMMIT]` | 0–5000 (0) | batches after which `COPY` commits; 0 is only at the end |
| `APPI[NFO]` | (`OFF`), `ON`, text | tells the server which script is running |
| `ERROR[LOGGING]` | (`OFF`), `ON [TABLE name] [TRUNCATE] [IDENTIFIER text]` | records errors in a table, by default `SPERRORLOG` |
| `INSTANCE` | identifier (`LOCAL`) | what to connect to if a logon does not say |
| `AUTORECOVERY` | (`OFF`) | `RECOVER` takes the suggested logs without asking |
| `FLAGGER` | (`OFF`), `ENTRY`, `INTERMEDIATE`, `FULL` | has the server report extensions of the SQL standard |
| `XQUERY` | `BASEURI`, `CONTEXT`, `NODE`, `ORDERING` | context of `XQUERY` |

The old settings `SPACE`, `SCAN` and `TRUNCATE` still work; `COLSEP`, `DEFINE` and `WRAP` have replaced them. `BUFFER` only changes the name in a message.

These can be set and shown so that scripts run, but **have no effect**: `CLOSECURSOR`, `COMPATIBILITY`, `COPYTYPECHECK`, `ESCCHAR`, `FLUSH`, `LOGSOURCE`,
`MAXDATA`, `SECUREDCOL`, `SHIFTINOUT`, `SQLPLUSCOMPATIBILITY`, `XMLFORMAT` and `XMLOPTIMIZATIONCHECK`.

## Reports

```sql
set linesize 40 pagesize 40 feedback off
ttitle left 'Salaries by department' right 'Page ' format 9 sql.pno skip 2
column dept heading 'Department' format a12
column name heading 'Name' format a10
column sal heading 'Monthly|salary' format $99,990
break on dept skip 1 on report
compute sum label 'Total' of sal on dept report

with emp(dept, name, sal) as (
  select 'Research', 'Adams', 1100 from dual union all
  select 'Research', 'Ford', 3000 from dual union all
  select 'Sales', 'Allen', 1600 from dual union all
  select 'Sales', 'Ward', 1250 from dual)
select dept, name, sal from emp order by dept, name;
```

prints

```text
Salaries by department           Page  1

                         Monthly
Department   Name         salary
------------ ---------- --------
Research     Adams        $1,100
             Ford         $3,000
************            --------
Total                     $4,100

Sales        Allen        $1,600
             Ward         $1,250
************            --------
Total                     $2,850

                        --------
Total                     $6,950
```

Groups and sums follow the order of the rows, so the query has to sort by the columns of `BREAK`.

### Columns

`COLUMN name option …` applies to every column with that name or alias until `COLUMN name CLEAR`.

| option | |
|---|---|
| `FOR[MAT] An`, `FORMAT model` | width of texts and dates; [format of numbers](#numbers) |
| `HEA[DING] text` | heading; `\|` begins a new line |
| `JUS[TIFY] {LEFT \| CENTER \| RIGHT}` | position of the heading |
| `NUL[L] text` | shown for null |
| `WRA[PPED]`, `WOR[D_WRAPPED]`, `TRU[NCATED]` | what happens to texts that are too long |
| `NOPRI[NT]`, `PRI[NT]` | hides the column, or shows it |
| `NEW_V[ALUE] name`, `OLD_V[ALUE] name` | puts the value in a substitution variable, for titles and later commands |
| `NEWL[INE]`, `FOLD_B[EFORE]`, `FOLD_A[FTER]` | begins a new line before or after the column |
| `ALI[AS] name`, `LIKE name` | another name; takes the options of another column |
| `ENTMAP {ON \| OFF}` | whether HTML escapes `<`, `>`, `&` and `"` |
| `ON`, `OFF`, `CLE[AR]`, `DEF[AULT]` | uses, ignores or forgets the options |

### Numbers

Models are those of the SQL function `TO_CHAR`:

| model | 1234.5 | |
|---|---|---|
| `99999.99` | `1234.50` | |
| `$99,990.00` | `$1,234.50` | |
| `00000` | `01235` | leading zeros |
| `9.99EEEE` | `1.23E+03` | |
| `999` | `####` | too small |

### Titles

A title consists of texts, variables and `LEFT`, `CENTER`, `RIGHT`, `COL n`, `TAB n`, `SKIP [n]`, `BOLD` and `FORMAT model`. The variables are `SQL.PNO` (page),
`SQL.LNO` (line), `SQL.USER`, `SQL.RELEASE`, `SQL.SQLCODE` and substitution variables, written without `&` so that each page gets their current value. `TTITLE OFF`
switches a title off without forgetting it.

### Sums

The functions of `COMPUTE` are `SUM`, `AVG`, `COU[NT]` (values that are not null), `NUM[BER]` (rows), `MIN[IMUM]`, `MAX[IMUM]`, `STD` and `VAR[IANCE]`.

## Output for other programs

**CSV.** `SET MARKUP CSV ON [DELIMITER character] [QUOTE {ON | OFF}]`

```sql
set markup csv on
set feedback off
select 1 id, 'say "hi"' text from dual;
```

```text

"ID","TEXT"
1,"say ""hi"""
```

The headings are preceded by an empty line, as in the original. `SET HEADING OFF` leaves out both; `PROMPT` can then write the headings.
`-M "CSV ON"` on the command line does the same as the setting. To write a file, use `SPOOL`, with `SET TERMOUT OFF` to write only there. There is a complete script [below](#scripts).

**HTML.** `SET MARKUP HTML ON [HEAD text] [BODY text] [TABLE text] [ENTMAP {ON | OFF}] [SPOOL {ON | OFF}] [PREFORMAT {ON | OFF}]`

```sql
set feedback off define off
set markup html on spool on
spool report.html
select 1 id, 'a < b & c' text from dual;
spool off
set markup html off
```

makes `report.html` a whole document, with a style sheet and this table:

```html
<p>
<table border='1' width='90%' align='center' summary='Script output'>
<tr>
<th scope="col">
ID
</th>
<th scope="col">
TEXT
</th>
</tr>
<tr>
<td align="right">
         1
</td>
<td>
a &lt; b &amp; c
</td>
</tr>
</table>
<p>
```

| option | |
|---|---|
| `SPOOL ON` | begins and ends spool files like documents; without it they contain only the tables |
| `HEAD`, `BODY`, `TABLE` | contents of the head, and attributes of the tags `<body>` and `<table>` |
| `ENTMAP OFF` | leaves `<`, `>`, `&` and `"` as they are, for values that are HTML themselves. **Only for values you trust**: they could contain scripts |
| `PREFORMAT ON` | text in `<pre>` instead of tables |

`-M "HTML ON"` on the command line makes a document of everything that is written to standard output.

**Fixed width.** `SET PAGESIZE 0 FEEDBACK OFF TRIMSPOOL ON TAB OFF LINESIZE 32767` gives rows without anything around them.

## Variables

There are two kinds, which are easily confused.

**Substitution variables** are texts that the program puts into a command before it does anything else. `&name` asks for the value if the variable is not
defined; `&&name` also defines it, so that it is asked for only once. A period ends the name: with `define s = scott`, `&s..emp` becomes `scott.emp`.

```text
SQL> define who = World
SQL> select 'Hello &who' greeting from dual;
old   1: select 'Hello &who' greeting from dual
new   1: select 'Hello World' greeting from dual

GREETING
-----------
Hello World
```

They are replaced within quotes too. If a text contains an ampersand before a word, use `SET DEFINE OFF`.

**Do not put values from others into statements this way**: they can change what the statement does. That is what bind variables are for.

Predefined are `_USER`, `_CONNECT_IDENTIFIER`, `_PRIVILEGE`, `_DATE`, `_EDITOR`, `_SQLPLUS_RELEASE`, `_O_VERSION`, `_O_RELEASE`, and after `HOST` and
`EDIT` also `_RC`, the exit status.

**Bind variables** have a type and go to the server as values:

```text
SQL> variable n number = 5
SQL> exec :n := :n * 2
SQL> print n
```

The types are `NUMBER`, `CHAR[(n)]`, `VARCHAR2(n)`, `NCHAR[(n)]`, `NVARCHAR2(n)`, `CLOB`, `NCLOB`, `BLOB`, `BFILE`, `REFCURSOR`, `BINARY_FLOAT` and
`BINARY_DOUBLE`. `PRINT` shows the rows of a `REFCURSOR` as a report, once.

## Scripts

The arguments of a script are the variables `&1`, `&2` and so on. A script without an extension gets `.sql`. Scripts may start others, up to 20 deep.

By default a script **goes on after errors and ends with status 0**. Nearly every script that runs unattended should begin with:

```sql
whenever sqlerror exit failure rollback
whenever oserror exit failure rollback
```

```text
WHENEVER {SQLERROR | OSERROR} {EXIT [status] [COMMIT | ROLLBACK] | CONTINUE [COMMIT | ROLLBACK | NONE]}
EXIT [status] [COMMIT | ROLLBACK]
```

The *status* is `SUCCESS` (0), `FAILURE` (1), `WARNING` (2), a number, `SQL.SQLCODE`, a substitution variable or a `:bind` variable; for `OSERROR` also
`OSCODE`. Unix keeps only its lowest eight bits, so `SQL.SQLCODE` may become 0 there. Errors in SQL\*Plus commands (`SP2-…`) do not count as SQL
errors.

**`EXIT` commits** unless it says `ROLLBACK` or `EXITCOMMIT` is off. The same happens at the end of the input.

After its commands a script given on the command line leads to the prompt, so end it with `EXIT`:

```sql
-- export.sql: rows of a department as CSV
whenever sqlerror exit failure rollback
set markup csv on
set feedback off verify off termout off
spool &2
select * from emp where deptno = &1;
spool off
exit
```

```powershell
sqlplus -L scott@dbhost/orcl "@export" 10 emp.csv
```

PowerShell needs the quotes around `@export`; other shells do not mind them.

For scripts that run unattended, the password can come from standard input. With `-S` the program reads it without showing a prompt, so another program can pass
it on:

```text
get-the-password | sqlplus -S -L scott@dbhost/orcl "@export" 10 emp.csv
```

Commands can come from standard input as well: `sqlplus -S /nolog < script.sql`, or in PowerShell `Get-Content script.sql | sqlplus -S /nolog`.

## Tuning

`SET AUTOTRACE ON` shows the execution plan and statistics after each statement, `TRACEONLY` without the rows, and `EXPLAIN` or `STATISTICS` only one of the
two. The statistics need the role `PLUSTRACE`, or other access to the `V$` views, and a second session. With `TRACEONLY EXPLAIN` queries are not executed,
but **`INSERT`, `UPDATE` and `DELETE` are**.

For large results more rows at a time save round trips. `-F` chooses these values, and `SET MARKUP CSV ON` and `SET FEEDBACK ONLY` do so while they are on. What
you have set yourself stays.

| | usual | `-F` |
|---|---|---|
| `ARRAYSIZE` | 15 | 100 |
| `ROWPREFETCH` | 1 | 2 |
| `LOBPREFETCH` | 0 | 16384 |
| `STATEMENTCACHE` | 0 | 20 |
| `PAGESIZE` (not with `FEEDBACK ONLY`) | 14 | 50000 |

`SET FEEDBACK ON SQL_ID` shows how the server identifies each statement, for example in `V$SQL`. The variable `_SQL_ID` contains it too.

## Administration

These need a connection `AS SYSDBA`, `AS SYSOPER` or the like. **They affect everybody who uses the database.**

| command | |
|---|---|
| `STARTUP [FORCE] [RESTRICT] [QUIET] [NOMOUNT \| MOUNT \| OPEN [READ ONLY \| READ WRITE]] [database]` | starts the instance; also `UPGRADE`, `DOWNGRADE` |
| `STARTUP PLUGGABLE DATABASE name [FORCE] [RESTRICT] [OPEN {READ ONLY \| READ WRITE} \| UPGRADE \| DOWNGRADE]` | opens a pluggable database |
| `SHU[TDOWN] [NORMAL \| IMMEDIATE \| TRANSACTIONAL [LOCAL] \| ABORT]` | stops the instance, or closes the pluggable database of the session |
| `ARCHIVE LOG LIST` | state of the redo logs |
| `RECOVER …` | media recovery with `ALTER DATABASE RECOVER`; asks for the logs it needs |

The product user profile (`SYSTEM.PRODUCT_PRIVS`) is respected: commands and roles that it disables are not available. It is no security measure, as other
programs ignore it.

## Differences from the original

The output was compared with that of the originals for many scripts: 11.2.0.4 without a connection and with an Oracle 19c server, and 21.9 for what is newer.
What remains:

**Missing**

- `STARTUP PFILE=…`: the server has to read its own parameter file.
- `ORADEBUG`, which needs the server's own protocol.
- Connections without a network to a database on the same computer. Without an identifier there is an ORA-12560.
- Scripts from the web (`@http://…`).
- The settings [without effect](#session-and-speed).

**Different on purpose**

- Where 11.2 and 21 print different texts, those of 11.2 are used. The usage notes of `-H` therefore do not mention newer options.
- Some bugs are not copied. For example, `GET` of a file that ends with an empty line swallows the commands after it in the original, and `HISTORY RUN` fails for
  PL/SQL.
- `WHENEVER OSERROR EXIT OSCODE` works as documented; the original rejects it.
- Command line options have to be written `-S` or `-SILENT`, not `-SIL`.

**Unavoidable**

- Byte counts and round trips of `AUTOTRACE`, since this is another client library.
- The `SQL_ID` of `EXPLAIN PLAN` and `SHOW ERRORS`.
- The text of ORA-12154 for an unknown alias.

**Not tried with a real server**: `STARTUP`, `SHUTDOWN` and `RECOVER`, connections `AS SYSDBA` and the like, `SHOW PDBS` with the rights it needs, and
`JSONPRINT` with the type JSON of 21c. Try them on a test database first.

## The code

| modules | |
|---|---|
| `main`, `cli`, `app` | the command line, the state of the program, and the loop that reads and dispatches commands |
| `input`, `interrupt`, `lexer`, `command`, `substitution`, `buffer`, `history` | what is typed |
| `settings`, `columns`, `breaks`, `titles`, `binds`, `timing`, `exit`, `prompts`, `files` | commands that change the state, talk to the user or use files |
| `session`, `execute`, `describe`, `autotrace`, `copy`, `admin`, `containers`, `dictionary`, `hierarchy`, `xquery`, `errorlog` | the database |
| `report`, `format`, `nls`, `json`, `html`, `feedback`, `message`, `output` | what is shown |

- **A new command** needs an entry in the enumeration and in the table `COMMANDS` of [command.rs](command.rs), and a line in `dispatch` of [app.rs](app.rs). The
  order of the table decides about ambiguous abbreviations.
- **A new setting** needs a field in `Settings`, its default, and a row in the table `SETTINGS` of [settings.rs](settings.rs). `SET`, `SHOW` and `STORE` then know
  it.
- **Failures** are values of the type `Failure`. Commands return them, and `SqlPlus::report` is the one place that prints them and does what `WHENEVER` says.

```powershell
cargo test --example sqlplus
```

runs the tests, which need no database. Those of [golden.rs](golden.rs) execute the commands in `golden/*.in` and compare the result with what the original printed
for them. To add a case, put the commands in the `.in` file and make the `.out` file with the original: `sqlplus -S /nolog < file.in`.
