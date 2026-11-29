# Feature Specification: Conditional and Text-Joining Functions (IF, CONCATENATE, FALSE)

**Feature Branch**: `003-formula-if-concatenate`

**Created**: 2026-11-29

**Status**: Draft

**Input**: User description: "implementar IF, CONCATENATE e FALSE() como funções reais no proto123-formula"

## Context

A real household-budget workbook created by another office suite (13 sheets, 1,850 formulas) opens in Proto123, but 1,043 of its formulas show `#NAME?` because the formula language evaluates only `SUM`, `AVERAGE`, `MIN`, `MAX`, and `COUNT`. Of those failures, 924 call `IF` directly, 36 are `SUM`s over `IF` results, 12 call `CONCATENATE`, and 71 are plain references to failing cells. `IF` is already listed as Tier 1 and `CONCATENATE` as Tier 2 in `docs/odf-conformance.md` §5.3.

`FALSE()` evaluates as the logical constant false only when it comes from an `.ods` file: the `.ods` reader rewrites `FALSE()` to the constant before parsing, so the 492 such cells in that workbook compute correctly (the other suite stores their cached result as the number `0`). Typed entry and CSV `=` fields send `FALSE()` to the ordinary function-call rule, so they show `#NAME?` today. This feature makes `TRUE()`/`FALSE()` constants in every entry path and protects that behavior.

## Clarifications

### Session 2026-11-29

- Q: If an `IF` formula refers (directly or through other cells) to a cell on a circular reference, does the `IF` cell show the circular-reference error even when that branch is not taken? → A: Yes. Both branches count as dependencies; any cycle through either branch gives `#CIRC!` even if that branch is not taken. FR-003 covers errors only, not circular results.
- Q: When an `IF` condition is text that looks like a number (such as `"5"` or `"0"`), is it read as that number or does it give `#VALUE!`? → A: Any text condition gives `#VALUE!`, including numeric-looking text, `"TRUE"`, and `""`, the same as arithmetic.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Conditional formulas calculate (Priority: P1)

A user opens a workbook whose cells choose between two results with `IF` (for example `=IF(B5=0;C5;"")` or `=IF(D7<0;0;D7)`). Each cell shows the chosen result instead of `#NAME?`, and the cells and totals that depend on it calculate too.

**Why this priority**: `IF` causes 960 of the 1,043 failures in the reference workbook, counting the `SUM`s over `IF` results. Without it the workbook cannot be used.

**Independent Test**: Load a workbook with `IF` formulas in the condition-true, condition-false, and two-argument forms. Check each result against the expected values below. Then change an input cell and check that the `IF` cell and a `SUM` over it update.

**Acceptance Scenarios**:

1. **Given** A1 = 0 and B1 = 7, **When** C1 holds `=IF(A1=0;B1;"")`, **Then** C1 shows 7.
2. **Given** A1 = 3, **When** C1 holds `=IF(A1=0;B1;"")`, **Then** C1 shows empty text (`""`), not zero and not an error.
3. **Given** A1 = -5, **When** C1 holds `=IF(A1<0;0;A1)`, **Then** C1 shows 0, and after A1 changes to 4, C1 shows 4.
4. **Given** A1 = 1, **When** C1 holds `=IF(A1>5;"big")`, **Then** C1 shows the logical value FALSE.
5. **Given** C1:C3 hold `IF` formulas that give 7, `""`, and 4, **When** C4 holds `=SUM(C1:C3)`, **Then** C4 shows 11.
6. **Given** the reference workbook, **When** it is opened, **Then** no `IF` formula and no formula that depends only on supported functions shows `#NAME?`.

---

### User Story 2 - Text-joining formulas calculate (Priority: P2)

A user has cells that build a label from several pieces with `CONCATENATE` (for example `=CONCATENATE(A1;" - ";B1)`). The cell shows the joined text, exactly as the same pieces joined with the `&` operator would.

**Why this priority**: It affects fewer cells (12 in the reference workbook) and is a Tier 2 function, but labels built this way are common in budgets and reports.

**Independent Test**: Enter `CONCATENATE` formulas with text, number, logical, and empty-cell arguments. Compare each result with the equivalent `&` expression.

**Acceptance Scenarios**:

1. **Given** A1 = "Rent" and B1 = 1200, **When** C1 holds `=CONCATENATE(A1;" - ";B1)`, **Then** C1 shows `Rent - 1200`.
2. **Given** any arguments, **When** `CONCATENATE(x;y;z)` is calculated, **Then** the result equals `x&y&z` for the same arguments, including errors and the length limit.
3. **Given** A1 holds `#DIV/0!`, **When** C1 holds `=CONCATENATE("x";A1)`, **Then** C1 shows `#DIV/0!`.
4. **Given** a `CONCATENATE` argument calls a function Proto123 does not have, **When** the cell is calculated, **Then** it shows `#NAME?` and the original formula text is kept for saving.

---

### User Story 3 - Logical constants stay correct (Priority: P3)

A user's workbook uses `FALSE()` and `TRUE()` as constants, alone or as `IF` results, whether they come from a file or are typed. They show FALSE and TRUE, take part in comparisons and arithmetic, and save back with the same canonical formula text and values.

**Why this priority**: It already works for `.ods` input. This story extends it to typed and CSV entry, and protects it while `IF` is added, because `IF` without a third argument must return the same FALSE value.

**Independent Test**: Load cells holding `=FALSE()`, `=TRUE()`, `=IF(1>2;1)`, and `=FALSE()+1`. Check the shown values, then save and reopen and compare the stored formulas.

**Acceptance Scenarios**:

1. **Given** A1 holds `=FALSE()`, **When** it is calculated, **Then** A1 shows FALSE, and `=A1+1` shows 1.
2. **Given** A1 holds `=IF(1>2;1)` and B1 holds `=FALSE()`, **When** C1 holds `=A1=B1`, **Then** C1 shows TRUE.
3. **Given** a workbook with `FALSE()`, `IF`, and `CONCATENATE` formulas, **When** it is saved and reopened, **Then** every formula is stored in valid OpenFormula syntax (logical constants as `TRUE()`/`FALSE()`), reads back to the same canonical formula text, and calculates to the same values.
4. **Given** a cell where the user types `=FALSE()`, **When** it is entered, **Then** it shows FALSE (not `#NAME?`), and its canonical formula text is `=FALSE`.

### Edge Cases

- **Branch errors not taken**: `=IF(TRUE();1;1/0)` shows 1. Only the chosen branch is calculated, so an error in the branch not taken does not appear.
- **Error in the condition**: `=IF(1/0;1;2)` shows `#DIV/0!`.
- **Non-logical conditions**: any nonzero number counts as true and zero as false. An empty cell counts as false. Any text condition gives `#VALUE!`, including text that looks like a number or a logical (`"5"`, `"0"`, `"TRUE"`) and empty text (`""`), the same as text in arithmetic.
- **Wrong argument count**: `IF` with fewer than 2 or more than 3 arguments, and `CONCATENATE` with no arguments, are rejected with an explicit error and never show a fake result.
- **Nested IF**: `=IF(A1>10;"high";IF(A1>5;"mid";"low"))` works at any nesting depth the formula language already accepts.
- **Range arguments**: a range given where a single value is expected gives `#VALUE!` when that argument is evaluated, never a silent guess: `=IF(A1:A3;1;2)`, `=IF(TRUE();A1:A3;1)` and `=CONCATENATE(A1:A3)` give `#VALUE!`. A range in the `IF` branch not taken is not evaluated, so `=IF(TRUE();1;A1:A3)` shows 1.
- **Unknown function in a branch**: `=IF(TRUE();NOSUCH();1)` shows `#NAME?`; `=IF(FALSE();NOSUCH();1)` shows 1.
- **Length limit**: `CONCATENATE` whose result exceeds the text limit (32,767 characters) gives `#VALUE!`, the same as `&`.
- **Case and spelling**: function names are matched without regard to case (`if`, `If`, `IF`), as for the existing functions.
- **Circular references**: an `IF` that reaches a circular reference through either branch, whether its own cell or any cell on a cycle, shows `#CIRC!`, as for other formulas, even if that branch is not taken. For example, `=IF(TRUE();1;C1)` in C1 shows `#CIRC!`, and so does `=IF(TRUE();1;D1)` when D1 is on a cycle.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The formula language MUST evaluate `IF(condition; value_if_true; value_if_false)` and return the value of the chosen branch with its type kept: number, text, logical, empty, or error.
- **FR-002**: `IF(condition; value_if_true)` with two arguments MUST return the logical value FALSE when the condition is false.
- **FR-003**: `IF` MUST calculate only the branch it chooses. An error value in the other branch MUST NOT affect the cell's value. Circular references are the exception: they are found from the references in both branches before calculation (see FR-008), so a cycle through either branch gives `#CIRC!`.
- **FR-004**: The `IF` condition MUST count a nonzero number or TRUE as true, and zero, FALSE, or an empty cell as false. An error MUST be passed on unchanged, and any text value, including numeric-looking text and `""`, MUST give `#VALUE!`.
- **FR-005**: The formula language MUST evaluate `CONCATENATE(text1; text2; …)` with one or more arguments, giving the same result as joining the same arguments with `&` from left to right. This covers number and logical formatting, empty cells, the first error found, and the text length limit.
- **FR-006**: `IF` and `CONCATENATE` called with an argument count outside their accepted range MUST give an explicit error (`#VALUE!`). A range where one value is expected MUST give `#VALUE!` when that argument is evaluated; an `IF` branch not taken is not evaluated (FR-003). Neither function MAY present a partial result.
- **FR-007**: `FALSE()` and `TRUE()` MUST keep evaluating to the logical constants, and the value of a two-argument `IF` with a false condition MUST compare equal to `FALSE()`.
- **FR-008**: Cells that refer to `IF` or `CONCATENATE` results MUST recalculate when any cell named in the condition or in either branch changes, including cells named only in the branch not currently taken.
- **FR-009**: Formulas using `IF`, `CONCATENATE`, `FALSE()`, and `TRUE()` MUST save in valid OpenFormula (`of:=`) syntax and survive save → reopen → recalculate with the same canonical formula text and values. Logical constants are written as `TRUE()`/`FALSE()`, so a file that stored a bare `of:=TRUE` is written back as `of:=TRUE()`; both forms read as the same constant.
- **FR-010**: A function that is still not implemented (such as a macro-defined function) MUST keep giving `#NAME?` when used inside `IF` or `CONCATENATE`, and its formula text MUST be kept for saving.
- **FR-011**: The new functions MUST behave identically in the browser, in the native terminal, and in headless use through the engine and crate APIs (there is no `proto123-cli` yet), because they live in the shared formula language.
- **FR-012**: `docs/odf-conformance.md` MUST list `IF` and `CONCATENATE` as implemented, with any difference from the OpenFormula definition stated.

### Key Entities

- **Function call**: a named function with its ordered arguments in a formula. It now resolves to `IF` and `CONCATENATE` in addition to the five aggregate functions.
- **Cell value**: the result of a calculation. It is a number, text, logical, empty, or error, and is returned unchanged from the chosen `IF` branch.
- **Precedents**: the cells a formula depends on. For `IF` this covers the condition and both branches.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: In the reference workbook, the formulas showing `#NAME?` drop from 1,043 to only those that (a) call a function Proto123 still does not have, such as the macro-defined sheet-name function inside the 12 `CONCATENATE` cells, (b) use syntax the formula language does not read, such as empty arguments (`IF(A1;;2)`), or (c) depend, directly or through other cells, on a formula in (a) or (b). The baseline measurement counts each group, and at most 12 formulas fall in (a).
- **SC-002**: In the reference workbook, every formula that no longer shows `#NAME?` matches the value the other suite cached, with 0 numeric or text differences, except formulas whose result differs only because they read a logical value where the other suite stored the number `0` (see Assumptions). The baseline measurement lists those exempt formulas, and each one is checked to differ for that reason alone.
- **SC-003**: 100% of the acceptance scenarios and edge cases above pass as exact-value checks.
- **SC-004**: Every workbook in the conformance corpus that uses `IF` or `CONCATENATE` keeps the same formula text and values after save and reopen.
- **SC-005**: Opening and recalculating the reference workbook takes no more than twice as long as it does today. Today it loads in about 50 ms in a release build. Both measurements use the same release-mode timing of file decode plus full recalculation (median of 10 runs), not an interactive session.

## Assumptions

- Argument separators, quoting, and the comparison operators are the ones the formula language already reads. No parsing change is needed beyond what `IF` and `CONCATENATE` calls require.
- Empty arguments, such as `IF(A1;;2)`, behave as the current parser handles them. Supporting them is out of scope unless the parser already accepts them.
- How `SUM` treats logical values inside ranges stays as it is today: it skips them. Matching the other suite's habit of counting them as numbers is a separate decision.
- Showing a logical `FALSE` where the other suite shows `0` is accepted, as OpenFormula defines `FALSE()` as a logical value.
- The same holds for formulas that read such a cell. Proto123 keeps its existing rules for logical values: a comparison of a logical with a number uses the type order Number < Text < Logical (so `FALSE()=0` is FALSE), `COUNT`/`AVERAGE`/`SUM` skip logicals inside ranges, and `&`/`CONCATENATE` write `FALSE`. Where the other suite read its stored `0` instead, the result may differ. Changing those rules is a separate decision.
- Macro or extension functions (such as `getcurrentsheetname()`) and the other Tier 1 and Tier 2 functions (`AND`, `OR`, `NOT`, `IFERROR`, `CONCAT`, and so on) are out of scope.
- The reference workbook is a local file the user downloaded. It is used only for manual checking and is not added to the corpus, because its provenance and license are not recorded.
