# Contract: IF, CONCATENATE, and Logical Constants

Extends [Spec 002's formula grammar contract](../../002-ods-csv-multisheet-io/contracts/formula-grammar.md) (§1 grammar, §3 evaluation, §4 OpenFormula mapping). Decisions: [research.md](../research.md) R1–R6.

## 1. Grammar

The grammar itself is unchanged. One parse rule is added:

- `TRUE()` and `FALSE()` (any case, optional `@`, whitespace allowed inside the parentheses as the lexer already allows) parse to the Bool constants, the same as `TRUE` and `FALSE`. Canonical text prints them without parentheses: typing `=FALSE()` stores `=FALSE`.
- `TRUE(x)` or `FALSE(x)` with arguments is an ordinary call and evaluates to `#NAME?`, as today.

## 2. Evaluation

| Expression | Result |
|---|---|
| `IF(c; t; f)` | Evaluate `c`. Error → that error. Text → `#VALUE!`. Empty, 0, or FALSE → evaluate and return `f`. Otherwise evaluate and return `t`. The branch not chosen is never evaluated. |
| `IF(c; t)` | As above, with `f` = FALSE (`Value::Bool(false)`). |
| `IF` with 0, 1, or ≥ 4 arguments | `#VALUE!` |
| `CONCATENATE(a1; …; an)`, n ≥ 1 | `((("" & a1) & a2) … & an)`: the same text, first error, and `#VALUE!` length rule as `&` |
| `CONCATENATE()` | `#VALUE!` |
| a range or across-sheet reference used as an `IF` or `CONCATENATE` argument | `#VALUE!` when that argument is evaluated |
| an unknown function anywhere inside | `#NAME?` when evaluated (an `IF` branch not taken is not evaluated) |

A branch value keeps its type. The existing top-level rule (a formula that yields Empty reads as `0`) still applies to the whole formula.

### Exact examples (SC-003)

| Formula | Inputs | Result |
|---|---|---|
| `=IF(A1=0;B1;"")` | A1=0, B1=7 | 7 |
| `=IF(A1=0;B1;"")` | A1=3 | `""` (Text) |
| `=IF(A1<0;0;A1)` | A1=-5 → 4 | 0 → 4 |
| `=IF(A1>5;"big")` | A1=1 | FALSE |
| `=SUM(C1:C3)` | C1:C3 = 7, `""`, 4 from IF | 11 |
| `=IF(TRUE();1;1/0)` | — | 1 |
| `=IF(1/0;1;2)` | — | `#DIV/0!` |
| `=IF("5";1;2)`, `=IF("";1;2)`, `=IF("TRUE";1;2)` | — | `#VALUE!` |
| `=IF(A1;1;2)` | A1 empty | 2 |
| `=IF(A1:A3;1;2)`, `=IF(TRUE();A1:A3;1)` | — | `#VALUE!` |
| `=IF(TRUE();1;A1:A3)` | — | 1 (the range branch is not evaluated) |
| `=IF(TRUE();NOSUCH();1)` | — | `#NAME?` |
| `=IF(FALSE();NOSUCH();1)` | — | 1 |
| `=IF(1)`, `=IF(1;2;3;4)` | — | `#VALUE!` |
| `=IF(A1>10;"high";IF(A1>5;"mid";"low"))` | A1=7 | `mid` |
| `=CONCATENATE(A1;" - ";B1)` | A1="Rent", B1=1200 | `Rent - 1200` |
| `=CONCATENATE("x";A1)` | A1=`#DIV/0!` | `#DIV/0!` |
| `=CONCATENATE(5)` | — | `"5"` (Text) |
| `=CONCATENATE(A1:A3)`, `=CONCATENATE()` | — | `#VALUE!` |
| `=IF(1>2;1)=FALSE()` | — | TRUE |
| `=FALSE()+1` | — | 1 |
| `=IF(TRUE();1;C1)` in C1 | — | `#CIRC!` |

## 3. OpenFormula mapping changes (§4 of Spec 002's contract)

| AST | OpenFormula body (write) | Read accepts |
|---|---|---|
| `Bool(true)` | `TRUE()` | `TRUE()`, `TRUE` |
| `Bool(false)` | `FALSE()` | `FALSE()`, `FALSE` |
| `Call IF […]`, `Call CONCATENATE […]` | `IF(a;b;c)`, `CONCATENATE(a;b)` (existing call rule) | same |

The round-trip requirement stays: `parse_of(print_of(e)) == e` for every AST the canonical parser produces.

## 4. Known differences from OpenFormula (to be listed in `docs/odf-conformance.md`)

- The 1-argument `IF(Condition)` is rejected with `#VALUE!`. OpenFormula returns TRUE() for a true condition.
- Empty (null) parameters such as `IF(A1;;2)` are not parsed. In typed entry this gives a syntax diagnostic. In an `.ods` file the formula is kept as protected text and shows `#NAME?`.
- Text-to-logical conversion (implementation-defined in OpenFormula §6.3.12) always gives `#VALUE!`.
- Circular references are found from every referenced cell, including the `IF` branch not taken.
