# Research: Conditional and Text-Joining Functions (IF, CONCATENATE, FALSE)

The source for OpenFormula behavior is the public OASIS standard *OpenDocument v1.2 Part 2: Recalculated Formula (OpenFormula) Format*, sections given below. No third-party spreadsheet source code was read (AGENTS.md rule 24).

## R1 — IF: argument count, short-circuit, deviations from OpenFormula

- **Decision**: `IF` accepts 2 or 3 arguments. Any other count gives `#VALUE!`. It evaluates the condition first. If the condition gives an error, that error is the result. Otherwise only the chosen branch is evaluated, and its value is returned unchanged: number, text, logical, empty, or error. With 2 arguments and a false condition, the result is `Value::Bool(false)`. A branch that is a range (`IF(TRUE();A1:A3)`) evaluates like any range outside an aggregate, which gives `#VALUE!`.
- **Rationale**: OpenFormula §6.15.4 says IF "only evaluates IfTrue, or IfFalse, and never both", and a missing IfFalse "is considered to be FALSE()". These match FR-001 to FR-003. The existing `eval` already returns `Value::Empty` for an empty-cell reference, and `evaluate` turns a top-level Empty into `0`. So `=IF(TRUE();A1)` with A1 empty shows 0, as any plain reference does, while a nested use such as `IF(…)&"x"` sees it as empty.
- **Deviations (recorded in `docs/odf-conformance.md` per FR-012)**:
  1. OpenFormula allows a 1-argument `IF(Condition)`, which returns TRUE() for a true condition. The spec (Edge Cases, FR-006) rejects fewer than 2 arguments with `#VALUE!`. The plan follows the spec. Supporting the 1-argument form would be a one-line change if the spec is amended later.
  2. OpenFormula defines empty (null) parameters (`IF(A1;;2)` gives 0 for the missing branch). The canonical parser rejects an empty argument, so typed entry gives a syntax diagnostic, and an `.ods` formula with `;;` stays a `ProtectedFormula`: it shows `#NAME?` and its text is kept byte for byte. This matches the spec assumption that empty arguments are out of scope.
- **Alternatives considered**: Evaluating both branches and choosing one afterwards was rejected. It breaks FR-003 (`=IF(TRUE();1;1/0)` must be 1) and does wasted work.

## R2 — IF condition conversion

- **Decision**: Empty → FALSE. Number or `Typed` → TRUE when the value is nonzero. Bool → itself. Error → passed on. Text, any text including `""`, `"0"`, `"5"`, and `"TRUE"` → `#VALUE!`. A range or an across-sheet single reference already evaluates to `#VALUE!` and is passed on like any error.
- **Rationale**: OpenFormula §6.3.12 defines Number (nonzero = TRUE) and an empty reference (FALSE). It leaves Text-to-Logical implementation-defined: it may be False, an error, or a locale-dependent parse. The 2026-11-29 clarification chose `#VALUE!`, which matches the existing `scalar()` rule for text in arithmetic. It is locale-free, so the result is the same on every target.
- **Alternatives considered**: Parsing numeric-looking text was rejected by the clarification, because it would differ from arithmetic and depend on locale.

## R3 — CONCATENATE is a left fold of `&`

- **Decision**: `CONCATENATE(a1; …; an)` with n ≥ 1 evaluates every argument left to right and folds them with the existing `binary(BinOp::Concat, acc, value)`, starting from `Value::Text("")`. Zero arguments give `#VALUE!`. A range argument evaluates to `#VALUE!` (as in R1), and that error is passed on.
- **Rationale**: OpenFormula §6.4.10 states that `&` "is equivalent to CONCATENATE(Left,Right)". FR-005 asks for the same result as `&`, including formatting, empty cells, the first error, and the 32,767-character limit. Folding through the same function gives that by construction, with no second copy of the formatting or length rules. Starting from `""` keeps the result Text for a single argument (`CONCATENATE(5)` = `"5"`, the same as `""&5`). It also changes no error order, because `""` is never an error. Every argument is evaluated, as with `&`, so a later argument's error can never come before an earlier one.
- **Cost**: Each step rebuilds the joined text, so n arguments cost O(n × length). The length is capped at 32,767 characters and the argument count by the 8,192-character input limit, so the worst case stays small. No accumulator type is needed.
- **Alternatives considered**: A separate joiner that collects the pieces and checks the length once would be faster for very many arguments. It was rejected because it would be a second implementation of `&` semantics that could drift (FR-005).

## R4 — Precedents and circular references need no change

- **Decision**: No change to `refs.rs` or `proto123-calc`. Tests are added to pin the behavior.
- **Rationale**: `Formula::references()` (`refs.rs` `collect`) walks every `Expr::Call` argument, so the condition and both branches are precedents (FR-008). `proto123-calc::recalc_with_old` gives `#CIRC!` to every formula that Kahn's topological order never reaches, meaning cycle members and their downstream dependents, without evaluating them. So `=IF(TRUE();1;C1)` in C1, and `=IF(TRUE();1;D1)` with D1 on a cycle, both show `#CIRC!`, as the clarification requires, even though the branch is not taken.
- **Alternatives considered**: Branch-sensitive (dynamic) dependencies were rejected. They would contradict the clarification and need a runtime dependency tracker.

## R5 — `TRUE()` / `FALSE()` in the canonical parser (gap found during planning)

- **Finding**: `parser.rs::parse_word` sends any word followed by `(` to `parse_call`, so typed `=FALSE()` (and CSV `=FALSE()`) becomes `Expr::Call { name: "FALSE", args: [] }`. That shows `#NAME?`. The first draft of the spec said `FALSE()` "already evaluates", but that held only for `.ods` input (the spec's Context now says so), where `openformula.rs::translate` rewrites `FALSE()` to `FALSE` before parsing. US3 scenario 1 and FR-007 therefore fail for typed entry today.
- **Decision**: `parse_call` returns `Expr::Bool(true|false)` when the name is `TRUE` or `FALSE` (any case) and the argument list is empty. The `()` collapse in `translate` is then redundant and is removed, so a single rule owns it. The canonical text of a typed `=FALSE()` is `=FALSE`, the same as after `.ods` load. `TRUE(1)` stays an unknown call (`#NAME?`), as today.
- **Rationale**: This keeps one AST form for logical constants. `IF` with 2 arguments then returns a value equal to `FALSE()` trivially (FR-007), and `parse(print(e)) == e` keeps holding.
- **Alternatives considered**: Evaluating `Call("FALSE", [])` in `eval::call` was rejected. It would leave two AST forms for the same constant, both needing printing, comparison, and OpenFormula rules.

## R6 — Write logical constants as `TRUE()` / `FALSE()` in OpenFormula (gap found during planning)

- **Finding**: `print.rs` prints `Expr::Bool` as bare `TRUE`/`FALSE` in both styles, so the `.ods` writer emits `of:=TRUE`. OpenFormula has no logical literal. §5.6 says "TRUE() is syntactically a function call with 0 parameters", and §4.5 says a Logical value is one of "TRUE() and FALSE()". A bare identifier is a named expression (§5.11), and the Identifier rule excludes the words TRUE and FALSE. So `of:=FALSE` is not valid OpenFormula, which breaks FR-009 and Principle IV.
- **Decision**: In `Style::OpenFormula`, `Expr::Bool` prints `TRUE()`/`FALSE()`. Canonical printing keeps `TRUE`/`FALSE`. The reader keeps accepting both forms (bare and with `()`), so existing files such as `corpus/valid/operators.ods` (`of:=TRUE`) still load. The `print_of`/`parse_of` round-trip holds because `TRUE()` reads back as `Expr::Bool`.
- **Alternatives considered**: Keeping bare `TRUE` was rejected because other suites may read it as an undefined named expression.

## R7 — Tests and corpus fixture

- **Decision**:
  - Formula `tests/it/eval.rs`: every acceptance scenario and edge case as exact-value checks (SC-003). This covers short-circuit, condition conversion, nesting, arity, ranges, the length limit, `CONCATENATE` = `&` equivalence over a table of mixed argument types and errors, and `#NAME?` inside `IF`/`CONCATENATE`.
  - Formula `tests/it/parse.rs` and `openformula.rs`: `TRUE()`/`FALSE()` parse to constants, `print_of(Bool)` gives `TRUE()`/`FALSE()`, and `IF`/`CONCATENATE` round-trip through `parse_of(print_of(e))`.
  - `proto123-calc` test binary: changing a cell named only in the branch not taken recalculates the dependent `SUM` (FR-008), and `#CIRC!` through a branch not taken (R4).
  - New fixture `corpus/valid/conditional-text.ods`, built from `corpus/src/valid/conditional-text.ods/content.xml`, with `.expect`. It covers 3-argument and 2-argument `IF`, `""` results, `SUM` over `IF`, nested `IF`, `CONCATENATE` with number/text/logical/empty arguments, `FALSE()`/`TRUE()`, and one call to an unknown function inside `CONCATENATE`. `cargo xtask ods-conformance` checks its values and round-trip (SC-004). This is original clean-room work, recorded in `ATTRIBUTION.md`.
- **Rationale**: The reference workbook is not redistributable (spec Assumptions), so SC-001 and SC-002 are checked by hand (quickstart §4). The fixture holds the same formula shapes in a form we can commit.
- **Not added**: no hostile-input sweep entry, because no crash is being fixed (rule 30). Deep `IF` nesting is already bounded by `MAX_DEPTH`, and `IF` adds one stack frame per level, the same as any call.

## R8 — Performance and size

- **Decision**: No new data structures. `IF` evaluates two of its three subtrees. `CONCATENATE` costs the same as the equivalent `&` chain.
- **Proof**: Time a release load of the reference workbook before and after (quickstart §4) against SC-005. Run `cargo xtask wasm` for the size report.
