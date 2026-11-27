/// Identity of a worksheet within its workbook. Unique in the workbook and never reused
/// in a session (Spec 002 data model `Worksheet.id`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SheetId(pub u32);
