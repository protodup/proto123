# Data Model: Conditional and Text-Joining Functions

No new types. The feature adds rules over existing types in `proto123-formula` and `proto123-value`.

## Existing types used

| Type | Where | Role in this feature |
|---|---|---|
| `Expr::Call { name, args }` | `proto123-formula/src/ast.rs` | `IF` and `CONCATENATE` calls. `name` is stored upper-case, so case-insensitive matching is already done by the parser. |
| `Expr::Bool(bool)` | same | The only AST form for `TRUE`, `FALSE`, `TRUE()`, `FALSE()` (research R5). |
| `Value` | `proto123-value` | `Empty`, `Number`, `Typed`, `Text`, `Bool`, `Error`. An `IF` branch result is returned unchanged. |
| `ErrorKind::{Value, Name, Circ, …}` | `proto123-value` | `#VALUE!` for arity, range, and text-condition errors. `#NAME?` for unknown functions. `#CIRC!` from calc. |
| `FormulaRef` / `Formula::references()` | `proto123-formula/src/refs.rs` | Precedents: the condition plus both branches (unchanged walk over all call arguments). |
| `ProtectedFormula` | `proto123-formula/src/protected.rs` | `.ods` formulas the language cannot parse (for example empty arguments `;;`). Shows `#NAME?` and is kept verbatim. |

## Conversion rules

### Condition → logical (IF only)

| Condition value | Result |
|---|---|
| `Empty` | FALSE |
| `Number(n)`, `Typed(t)` | `n != 0` (respectively `t.value() != 0`) |
| `Bool(b)` | `b` |
| `Text(_)` (any, including `""`) | `#VALUE!` |
| `Error(e)` | `Error(e)` |

### Argument → text piece (CONCATENATE)

The same as `&` (`eval.rs` `Piece::of`): Text stays as it is, Number and `Typed` use `format_full`, Bool gives `TRUE`/`FALSE`, and Empty gives `""`. Errors and the 32,767-character limit are handled by `binary(BinOp::Concat, …)`.

## Argument rules

| Function | Accepted count | Range argument | Evaluation |
|---|---|---|---|
| `IF` | 2–3 | condition or branch → `#VALUE!` when it is evaluated | condition first, then only the chosen branch |
| `CONCATENATE` | ≥ 1 | → `#VALUE!` (first error wins) | every argument, left to right |
| `TRUE`, `FALSE` | 0 (parsed as constants) | — | — |

## State and recalculation

Nothing new is stored. A cell's precedents are its formula's references, which include the branch not taken. So an edit to any of them puts the cell in the dirty set, and a cycle through any branch makes the cell unreachable in the topological order, which gives `#CIRC!` (research R4).

## Serialization

| AST | Canonical text | OpenFormula body |
|---|---|---|
| `Call IF [c, t, f]` | `IF(c,t,f)` | `IF(c;t;f)` |
| `Call CONCATENATE [a, b]` | `CONCATENATE(a,b)` | `CONCATENATE(a;b)` |
| `Bool(true)` | `TRUE` | `TRUE()` (changed, R6) |
| `Bool(false)` | `FALSE` | `FALSE()` (changed, R6) |
