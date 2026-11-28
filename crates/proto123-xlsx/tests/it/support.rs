//! Builders for small `.xlsx` packages in the tests: the minimal parts ECMA-376 requires, plus
//! whatever a test adds or overrides.

use proto123_package::PackageWriter;

pub const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const CT_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
pub const MAIN_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const WS_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const REL_BASE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DOS_TIME: u32 = 0x0021_0000;

/// Packs parts into a deflated ZIP package, in the order given.
pub fn zip(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut writer = PackageWriter::new();
    for (name, data) in parts {
        writer.add_deflated(name, data);
    }
    writer.finish(DOS_TIME)
}

/// A worksheet part around `body` (the children of `worksheet`, such as `sheetData`).
pub fn worksheet(body: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}">{body}</worksheet>"#
    )
}

/// A `sheetData` element holding the given `row` elements.
pub fn sheet_data(rows: &str) -> String {
    format!("<sheetData>{rows}</sheetData>")
}

/// The package-level root relationships, with the office document at `target`.
pub fn root_rels(target: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}"><Relationship Id="rId1" Type="{REL_BASE}/officeDocument" Target="{target}"/></Relationships>"#
    )
}

/// A relationships part from `(id, type, target, external)` entries. A type without `http`
/// is a suffix of the officeDocument relationship namespace (`worksheet`, `styles`).
pub fn rels(entries: &[(&str, &str, &str, bool)]) -> String {
    let mut out =
        format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}">"#);
    for (id, kind, target, external) in entries {
        out.push_str(&relationship(id, kind, target, *external));
    }
    out.push_str("</Relationships>");
    out
}

/// One `Relationship` element.
pub fn relationship(id: &str, kind: &str, target: &str, external: bool) -> String {
    let kind = if kind.starts_with("http") {
        kind.to_owned()
    } else {
        format!("{REL_BASE}/{kind}")
    };
    let mode = if external {
        r#" TargetMode="External""#
    } else {
        ""
    };
    format!(r#"<Relationship Id="{id}" Type="{kind}" Target="{target}"{mode}/>"#)
}

/// A `[Content_Types].xml` with the given `(part, content type)` overrides.
pub fn content_types(overrides: &[(String, String)]) -> String {
    let mut out = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="{CT_NS}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#
    );
    for (part, kind) in overrides {
        out.push_str(&format!(
            r#"<Override PartName="{part}" ContentType="{kind}"/>"#
        ));
    }
    out.push_str("</Types>");
    out
}

/// A `styles.xml` with the given `numFmts` and `cellXfs` bodies.
pub fn styles(num_fmts: &str, cell_xfs: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}"><numFmts count="0">{num_fmts}</numFmts><cellXfs count="0">{cell_xfs}</cellXfs></styleSheet>"#
    )
}

/// A `sharedStrings.xml` with the given `si` bodies.
pub fn sst(items: &str) -> String {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><sst xmlns="{MAIN}">{items}</sst>"#)
}

/// A complete workbook. Sheet `i` is `xl/worksheets/sheet{i+1}.xml` unless a target is given.
#[derive(Default)]
pub struct Book {
    pub date1904: bool,
    /// `(name, state, worksheet xml)`; `state` is `""` for visible.
    pub sheets: Vec<(String, String, String)>,
    /// Relationship type suffix per sheet (`worksheet`, `chartsheet`); default `worksheet`.
    pub kinds: Vec<String>,
    /// Target per sheet, as written in the workbook rels; default `worksheets/sheet{i+1}.xml`.
    pub targets: Vec<String>,
    pub sst: Option<String>,
    pub styles: Option<String>,
    /// Replaces the generated `workbook.xml`.
    pub workbook_xml: Option<String>,
    /// Replaces the content type of the workbook part.
    pub main_type: Option<String>,
    /// Inserted after `sheets` in `workbook.xml`, for `definedNames` and the like.
    pub workbook_tail: String,
    /// Extra `Relationship` entries in the workbook rels.
    pub workbook_rels_extra: String,
    /// Extra parts, added as they are.
    pub extra: Vec<(String, Vec<u8>)>,
    /// Sheet-rels parts keyed by sheet index.
    pub sheet_rels: Vec<(usize, String)>,
}

impl Book {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sheet(mut self, name: &str, xml: String) -> Self {
        self.sheets.push((name.to_owned(), String::new(), xml));
        self
    }

    pub fn sheet_state(mut self, name: &str, state: &str, xml: String) -> Self {
        self.sheets.push((name.to_owned(), state.to_owned(), xml));
        self
    }

    /// Every part of the package, in package order.
    pub fn parts(&self) -> Vec<(String, Vec<u8>)> {
        let mut parts: Vec<(String, Vec<u8>)> = vec![(
            "_rels/.rels".to_owned(),
            root_rels("xl/workbook.xml").into_bytes(),
        )];
        let mut overrides = vec![(
            "/xl/workbook.xml".to_owned(),
            self.main_type
                .clone()
                .unwrap_or_else(|| MAIN_TYPE.to_owned()),
        )];
        let mut wb_rels = String::new();
        let mut sheets_xml = String::new();
        let mut body_parts = Vec::new();
        for (i, (name, state, xml)) in self.sheets.iter().enumerate() {
            let target = self
                .targets
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("worksheets/sheet{}.xml", i + 1));
            let kind = self.kinds.get(i).map_or("worksheet", String::as_str);
            let rid = format!("rId{}", i + 1);
            let state_attr = if state.is_empty() {
                String::new()
            } else {
                format!(r#" state="{state}""#)
            };
            sheets_xml.push_str(&format!(
                r#"<sheet name="{name}" sheetId="{}" r:id="{rid}"{state_attr}/>"#,
                i + 1
            ));
            wb_rels.push_str(&relationship(&rid, kind, &target, false));
            let part = format!("xl/worksheets/sheet{}.xml", i + 1);
            body_parts.push((part.clone(), xml.as_bytes().to_vec()));
            overrides.push((format!("/{part}"), WS_TYPE.to_owned()));
        }
        let mut next = self.sheets.len() + 1;
        if let Some(sst) = &self.sst {
            wb_rels.push_str(&relationship(
                &format!("rId{next}"),
                "sharedStrings",
                "sharedStrings.xml",
                false,
            ));
            body_parts.push(("xl/sharedStrings.xml".to_owned(), sst.as_bytes().to_vec()));
            next += 1;
        }
        if let Some(styles) = &self.styles {
            wb_rels.push_str(&relationship(
                &format!("rId{next}"),
                "styles",
                "styles.xml",
                false,
            ));
            body_parts.push(("xl/styles.xml".to_owned(), styles.as_bytes().to_vec()));
        }
        wb_rels.push_str(&self.workbook_rels_extra);
        let pr = if self.date1904 {
            r#"<workbookPr date1904="1"/>"#
        } else {
            ""
        };
        let workbook = self.workbook_xml.clone().unwrap_or_else(|| {
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{REL}">{pr}<sheets>{sheets_xml}</sheets>{tail}</workbook>"#,
                tail = self.workbook_tail
            )
        });
        body_parts.push(("xl/workbook.xml".to_owned(), workbook.into_bytes()));
        body_parts.push((
            "xl/_rels/workbook.xml.rels".to_owned(),
            format!(r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG_REL}">{wb_rels}</Relationships>"#)
                .into_bytes(),
        ));
        for (index, rels_xml) in &self.sheet_rels {
            body_parts.push((
                format!("xl/worksheets/_rels/sheet{}.xml.rels", index + 1),
                rels_xml.as_bytes().to_vec(),
            ));
        }
        body_parts.extend(self.extra.iter().cloned());
        let types = content_types(&overrides);
        let mut all = vec![("[Content_Types].xml".to_owned(), types.into_bytes())];
        all.append(&mut parts);
        all.extend(body_parts);
        all
    }

    /// The package bytes.
    pub fn bytes(&self) -> Vec<u8> {
        zip(&self.parts())
    }
}
