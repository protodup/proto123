# Contract: Formula Grammar Additions, Sheet References, and OpenFormula Mapping

Extends [Spec 001's grammar](../../001-foundational-mvp/contracts/formula-grammar.md). Entry classification (§1 there) is unchanged, except for the text-length check (FR-063). Decisions: research R10, R13, R15, R16.

## 1. Canonical grammar (typed entry, formula bar, CSV `=` fields)

```
formula    = compare ;
compare    = concat  { ("=" | "<>" | "<=" | ">=" | "<" | ">") concat } ;  (* bp 2, left *)
concat     = expr    { "&" expr } ;                                        (* bp 5, left *)
expr       = term    { ("+" | "-") term } ;                                (* bp 10 *)
term       = power   { ("*" | "/") power } ;                               (* bp 20 *)
power      = postfix { "^" postfix } ;                                     (* bp 30, left *)
postfix    = unary   { "%" } ;                                             (* bp 35 *)
unary      = ("-" | "+") unary | primary ;                                 (* bp 40 *)
primary    = number | string | "TRUE" | "FALSE" | errorlit
           | [sheetpart] (range | ref) | call | "(" formula ")" ;
string     = '"' { any char except '"' | '""' } '"' ;
call       = ["@"] name "(" [ arg { ("," | ";") arg } ] ")" ;              (* zero args allowed *)
name       = letter { letter | digit | "." | "_" } ;
sheetpart  = sheet [ ":" sheet ] "!" ;
sheet      = ["$"] ( bare | "'" { any char except "'" | "''" } "'" ) ;
bare       = (unicode letter | "_") { unicode letter | unicode digit | "_" | "." } ;
```

- `-2^2` is still `4`, and `2^3^2` is still `64` (Spec 001). New: `-50%` is `-0.5`; `2^50%` is `2^0.5`; `1+2&3` is `"33"`; `1<2=TRUE` is `TRUE` (left-associative: `(1<2)=TRUE`).
- A `sheetpart` binds to the reference right after it: `Jan:Mar!B2:C4` is one range across sheets. `Sheet1!A1:B2` is a range on `Sheet1`. `Sheet1!A1:Sheet2!B2` is a syntax error: a range has one sheet part.
- `bare` sheet names are tried only before `!`. Without `!`, an identifier is a function name (if `(` follows) or an error.
- `$` before a sheet sets `SheetRef.abs` (FR-003). It is kept through editing, renames, and save and open, and it changes no behavior in this slice.
- Limits from Spec 001 stay: input ≤ 8,192 characters, nesting ≤ 256. A string literal over 32,767 code points is a syntax diagnostic.

### Canonical printing
- Operators print as written above, with no spaces. Strings print with `"` doubled. Function names print upper-case with their dots.
- Sheet names print bare only if they match `[A-Za-z_][A-Za-z0-9_.]*`, are not reference-shaped (`RefAddr::classify` ≠ `NotARef`), and are not `TRUE`/`FALSE` ignoring case. Otherwise they print quoted with `'` doubled: `'Costs 2026'!B2`, `'It''s'!A1`, `'A1'!B2`, `'Março'!A1`.
- A range across sheets prints its end sheets in tab order (FR-062). The printer cannot see tab order, so normalization happens when the formula is committed or loaded: the engine swaps reversed ends using `Workbook::span`.

## 2. `.xlsx` flavour (`Flavour::Xlsx`)

Same grammar, plus:
- Function names: a leading `_xlfn.`, `_xlws.`, or `_xludf.` is removed (`_xlfn.XLOOKUP` → `XLOOKUP`, which evaluates to `#NAME?` until implemented).
- `'Jan:Mar'!B2` (quoted span): if the quoted name contains exactly one `:`, it is read as `Jan:Mar!B2` (FR-056).
- Untranslatable (the whole formula becomes its stored value, FR-056): any `[` (structured references, external workbook `[1]Sheet1!A1`), `{` (inline arrays), a bare identifier that is not a call (named expressions), whole-column or whole-row references (`A:A`, `1:1`), the space intersection operator, error literals other than the five Proto123 tokens, and any parse failure.

## 3. Evaluation additions (FR-053)

| Expression | Result |
|---|---|
| `x%` | `x / 100` (number coercion as for arithmetic) |
| `a & b` | Text. Numbers use `format_full` (no width limit), Booleans `TRUE`/`FALSE`, Empty `""`, Text as is, `Typed` its number. `#VALUE!` if the combined length > 32,767, checked before building the text |
| `a = b`, `<>`, `<`, `<=`, `>`, `>=` | Bool. Number vs Number by value. Text vs Text ignoring case (`str::to_lowercase`, then code point order). Empty is `0` against a Number and `""` against Text; Empty vs Empty is equal. Different types: Number < Text < Boolean. Bool vs Bool: `FALSE < TRUE` |
| any operator with an Error operand | the leftmost Error |
| `Ref`/`Range` to a missing sheet | `#REF!` |
| `Ref` with `Across` where one value is needed | `#VALUE!` |
| `Range` with `Across` in `SUM`/`AVERAGE`/`MIN`/`MAX`/`COUNT` | every covered cell on every sheet in the span, sheet by sheet in tab order, row-major within each |
| unknown function name | `#NAME?` (name and arguments kept) |

The result of a formula may now be Number, Text, Bool, or Error. Text results are left-aligned. Bool results show `TRUE`/`FALSE`.

## 4. OpenFormula mapping (`openformula.rs`; `.ods` read and write, FR-024, FR-054)

The attribute value is `of:=` + body. On read, a value whose namespace prefix (before `:=`) does not resolve to `urn:oasis:names:tc:opendocument:xmlns:of:1.2` becomes a `ProtectedFormula`.

| AST | OpenFormula body |
|---|---|
| `Ref { None, A1 }` | `[.A1]` (with `$` flags: `[.$A$1]`) |
| `Range { None, A1, B10 }` | `[.A1:.B10]` |
| `Ref { One(Sheet2), A1 }` | `[Sheet2.A1]`; quoted when needed: `['Costs 2026'.B2]`, `['It''s'.A1]` |
| `abs` sheet | `[$Sheet2.A1]`, `[$'Costs 2026'.B2]` |
| `Range { One(S), A1, B2 }` | `[S.A1:.B2]` |
| `Range { Across(Jan, Mar), B2, C4 }` | `[Jan.B2:Mar.C4]` |
| `Ref { Across(Jan, Mar), B2 }` | `[Jan.B2:Mar.B2]` |
| function call | `NAME(a;b)` (`;` separator, zero args `NAME()`) |
| string | `"text"` with `""` |
| Bool | `TRUE` / `FALSE` (read: also `TRUE()` / `FALSE()`) |
| error literal | `#DIV/0!` etc.; read: `[.#REF!]` and `[#REF!]` → `#REF!` |
| operators | same symbols as canonical (`&`, `=`, `<>`, `%`, …) |

- Sheet names in OpenFormula are quoted when they contain anything other than letters, digits, and `_`, or start with a digit. Read accepts both forms.
- Read: a reference whose end has no sheet (`[Sheet1.A1:.B2]`) uses the start's sheet. A reference whose end names a different sheet is a range across sheets.
- Read → `Unsupported` (kept as a `ProtectedFormula`): `~` (union), `!` (intersection), `{` (inline array), `[.A:.A]` / `[.1:.1]`, a bare identifier that is not a call (named expression), `['file:…'#…]` / `'…'#` (other document), and any token the canonical grammar has no AST form for. `Syntax` errors (malformed text) are kept as protected formulas too and counted the same way.
- Round-trip requirement (SC-014): `parse_of(print_of(e)) == e` for every AST the canonical parser can produce, and `canonical(parse_of(x))` is stable through `.ods` save and open.

## 5. Sheet-rename rewrite (FR-011)

`Formula::rename_sheet(old, new)` replaces every `SheetRef` whose name equals `old` ignoring case with `new` (keeping `abs`), and recomputes `canonical`. Protected formulas are never rewritten (FR-054). Examples: `='Costs 2026'!B2*2` → `=Costs!B2*2`; `=SUM(Jan:Mar!B2)` with `Mar` → `Q1 end` gives `=SUM(Jan:'Q1 end'!B2)`.
